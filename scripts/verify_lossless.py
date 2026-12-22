#!/usr/bin/env python3
"""Independent Python-generated WKB/EWKB CLI bit-preservation checks."""
from pathlib import Path
import json
import math
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / 'target/release/topobuf'

def invoke(*args, success=True):
    result = subprocess.run([str(BINARY), *map(str, args)], cwd=ROOT, capture_output=True, text=True)
    if (result.returncode == 0) != success:
        raise AssertionError(f'{args}: {result.stderr}')
    return result

def source(kind, dimensions, ewkb, big):
    prefix = '>' if big else '<'
    typ = kind | (0xA0000000 if dimensions == 3 else 0x20000000) if ewkb else kind + (1000 if dimensions == 3 else 0)
    out = struct.pack(prefix + 'BI', 0 if big else 1, typ)
    if ewkb:
        out += struct.pack(prefix + 'I', 3857)
    tiny = struct.unpack('<d', struct.pack('<Q', 1))[0]
    p = [0.1, -0.0, tiny][:dimensions]
    points = [p] if kind == 1 else [p, p, [math.nextafter(0.1, math.inf), 0.0, -0.0][:dimensions], [120.12345678901234, -45.98765432109876, 0.1][:dimensions]]
    if kind == 2:
        out += struct.pack(prefix + 'I', len(points))
    out += b''.join(struct.pack(prefix + 'd' * dimensions, *point) for point in points)
    return out

def main():
    if not BINARY.is_file():
        raise SystemExit('Run cargo build --release --workspace first')
    count = 0
    with tempfile.TemporaryDirectory(prefix='topobuf-exact-cli-') as tmp:
        directory = Path(tmp)
        for kind in [1, 2]:
            for dimensions in [2, 3]:
                for ewkb in [False, True]:
                    for big in [False, True]:
                        original = source(kind, dimensions, ewkb, big)
                        dialect = 'ewkb' if ewkb else 'wkb'
                        for codec in ['none', 'gzip', 'brotli', 'zstd', 'shuffle-zstd']:
                            key = f'{kind}-{dimensions}-{dialect}-{big}-{codec}'
                            src = directory / (key + '.' + dialect)
                            out = directory / (key + '.topobuf')
                            back = directory / (key + '.restored.' + dialect)
                            src.write_bytes(original)
                            invoke('encode', src, out, '--srid', 3857, '--compression', codec)
                            invoke('validate', out)
                            args = ['decode', out, back, '--to', dialect]
                            if big:
                                args.append('--big-endian')
                            invoke(*args)
                            if back.read_bytes() != original:
                                raise AssertionError(f'WKB/EWKB bytes changed: {key}')
                            count += 1
        for flag in ['--scale', '--grid-size']:
            invoke('encode', src, directory / 'forbidden.topobuf', flag, '1', success=False)
    report = {'wire_version': '0.2', 'coordinate_storage': 'FLOAT64_BITS',
        'exact_binary_roundtrips': count, 'codecs': ['none','gzip','brotli','zstd', 'shuffle-zstd'],
        'removed_lossy_flags_rejected': 2,
        'source': 'Python struct binary64; independent of Rust WKB writer',
        'coverage': 'Point/LineString x XY/XYZ x WKB/EWKB x little/big-endian x five codecs'}
    path = ROOT / 'out/lossless-cli-report.json'
    path.parent.mkdir(exist_ok=True)
    path.write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps(report))

if __name__ == '__main__':
    main()
