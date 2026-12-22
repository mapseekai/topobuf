"""Run a pinned CLI writer. Set TOPOBUF_DATABASE_URL to the local benchmark database."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

MODES = ['spatial', 'layer', 'sequential']
TABLES = [('features', 115004), ('segments', 1375851)]
PREFIXES = [100000, 500000, 1000000]


def measure(cli, core, table, rows, mode, run, *, binary="topobuf", prefix=""):
    out = Path(f'{prefix}{table}.{cli}.{mode}.topobuf')
    if cli == 'postgis':
        args = ['postgis', out, '--sql-file', table+'.sql', '--allow-plaintext',
                '--statement-timeout-ms', '900000']
    else:
        args = ['encode', table+'.ndjson', out, '--from', 'ewkb-ndjson', '--epsg', '4326']
    command = ['taskset', '-c', core, binary, *args, '--force', '--partition', mode]
    start = time.monotonic()
    child = subprocess.Popen(command)
    fds = Path(f'/proc/{child.pid}/fd')
    peak = 0
    while True:
        pid, code, usage = os.wait4(child.pid, os.WNOHANG)
        if pid:
            break
        try:
            temporary = sum(fd.stat().st_size for fd in fds.iterdir()
                            if '(deleted)' in os.readlink(fd))
            peak = max(peak, temporary)
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            # A file can close between listing it and reading its size.
            pass
        time.sleep(.05)
    duration = time.monotonic() - start
    child.returncode = os.waitstatus_to_exitcode(code)
    if child.returncode:
        raise subprocess.CalledProcessError(child.returncode, command)
    with out.open('rb') as f:
        digest = hashlib.file_digest(f, 'sha256').hexdigest()
    print(json.dumps(dict(table=table, cli=cli, mode=mode, run=run, rows=rows, binary=binary,
                          seconds=round(duration, 3), rss_kib=usage.ru_maxrss,
                          spool_bytes=peak, bytes=out.stat().st_size, sha256=digest)), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', choices=['postgis', 'ndjson'])
    parser.add_argument('core')
    parser.add_argument('--prefixes', action='store_true')
    args = parser.parse_args()
    if args.prefixes:
        for n in PREFIXES:
            name = f'rail{n}'
            if args.cli == 'postgis':
                Path(name+'.sql').write_text(Path('segments.sql').read_text().strip()+f' limit {n}\n')
            else:
                with open(name+'.ndjson', 'wb') as f:
                    subprocess.run(['head', '-n', str(n), 'segments.ndjson'], stdout=f, check=True)
            measure(args.cli, args.core, name, n, 'spatial', 1)
        return
    for table, rows in TABLES:
        for i in range(3):
            for mode in MODES[i:] + MODES[:i]:
                measure(args.cli, args.core, table, rows, mode, i+1)


if __name__ == '__main__':
    main()
