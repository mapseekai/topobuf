"""Run in the prepared stream benchmark directory with two saved CLI binaries."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import subprocess

from run import measure, MODES


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("--cores", nargs=2, default=["2", "3"])
    args = parser.parse_args()
    for table, n, modes in [('features', 115004, ['spatial']),
                            ('segments', 1375851, MODES),
                            ('ten', 10000000, ['spatial'])]:
        for mode in modes:
            for label, binary in [('before', args.before), ('after', args.after)]:
                with ThreadPoolExecutor(2) as pool:
                    jobs = [pool.submit(measure, cli, core, table, n, mode, 1,
                                        binary=str(binary.resolve()), prefix=label+'.')
                            for cli, core in zip(['postgis', 'ndjson'], args.cores)]
                    for job in jobs:
                        job.result()
            for cli in ['postgis', 'ndjson']:
                filename = f'{table}.{cli}.{mode}.topobuf'
                subprocess.run(['cmp', 'before.'+filename, 'after.'+filename], check=True)


if __name__ == "__main__":
    main()
