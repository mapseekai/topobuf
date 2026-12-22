"""Build local preview archives from verified outputs. Never publish packages."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
VERSION = json.loads((ROOT / 'package.json').read_text())['version']


def run(*args, cwd=ROOT):
    subprocess.run(args, cwd=cwd, check=True)


def native(dest):
    system = {'Linux': 'linux', 'Darwin': 'macos', 'Windows': 'windows'}[platform.system()]
    arch = {'x86_64': 'x64', 'amd64': 'x64', 'arm64': 'arm64', 'aarch64': 'arm64'}[platform.machine().lower()]
    name = 'topobuf.exe' if system == 'windows' else 'topobuf'
    binary = ROOT / 'target' / 'release' / name
    if subprocess.check_output([binary, '--version'], text=True).strip() != f'topobuf {VERSION}':
        raise RuntimeError('Rebuild the release binary for this version')
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        for src in (binary, ROOT / 'LICENSE', ROOT / 'docs' / 'CLI.md', ROOT / 'examples' / 'adjacent.geojson'):
            shutil.copy2(src, folder)
        run(folder / name, 'encode', 'adjacent.geojson', 'adjacent.topobuf', cwd=folder)
        run(folder / name, 'validate', 'adjacent.topobuf', cwd=folder)
        shutil.make_archive(str(dest / f'topobuf-{VERSION}-{system}-{arch}'),
                            'zip' if system == 'windows' else 'gztar', folder)


def sdk(dest):
    for name in ['topobuf', 'topobuf-cli', 'topobuf-postgis', 'topobuf-wasm']:
        shutil.copy2(ROOT / 'target' / 'package' / f'{name}-{VERSION}.crate', dest)
    pnpm = shutil.which('pnpm')
    for name in ['topobuf-js', 'topobuf-worker']:
        package = ROOT / 'packages' / name
        meta = json.loads((package / 'package.json').read_text())
        if meta['version'] != VERSION or meta['license'] != 'Apache-2.0' or not meta['private']:
            raise ValueError(f'Check {name} metadata')
        if (package / 'LICENSE').read_bytes() != (ROOT / 'LICENSE').read_bytes():
            raise ValueError(f'Check {name} license')
        run(pnpm, 'pack', '--pack-destination', dest, cwd=package)
    with tempfile.TemporaryDirectory() as tmp:
        client = Path(tmp)
        (client / 'package.json').write_text('{"private":true,"type":"module"}')
        run('npm', 'install', '--ignore-scripts', '--offline', '--no-audit', '--no-fund',
            '--cache', client / 'cache', *sorted(dest.glob('*.tgz')), cwd=client)
        run('node', '--input-type=module', '-e', """
            import { TopoBufDataset } from '@topobuf/js';
            import { TopoBufWorkerPool } from '@topobuf/worker';
            import { readFileSync } from 'node:fs';
            import init from '@topobuf/js/wasm';
            await init({module_or_path: readFileSync('node_modules/@topobuf/js/wasm/topobuf_wasm_bg.wasm')});
            const ds = await TopoBufDataset.open(new Uint8Array(readFileSync(process.argv[1])));
            try {
                if (!ds.entries().length || typeof TopoBufWorkerPool !== 'function') throw Error('Missing SDK');
                await ds.readChunk(0);
            } finally { ds.close(); }
        """, ROOT / 'tests/browser/fixtures/shuffle-zstd.topobuf', cwd=client)
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        for path in ['LICENSE', 'README.md', 'README.zh-CN.md', 'CHANGELOG.md',
                     'crates/topobuf/proto/topobuf.proto', 'examples/adjacent.geojson',
                     '.github/workflows/preview.yml', 'benchmarks/building/README.md', 'benchmarks/lucc/README.md',
                     'tests/browser/fixtures/zstd.topobuf', 'tests/browser/fixtures/shuffle-zstd.topobuf']:
            (folder / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(ROOT / path, folder / path)
        shutil.copytree(ROOT / 'docs', folder / 'docs')
        shutil.make_archive(str(dest / f'topobuf-{VERSION}-docs'), 'zip', folder)
    shutil.make_archive(str(dest / f'topobuf-{VERSION}-demo'), 'zip', ROOT / 'examples/browser-demo/dist')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('kind', choices=['native', 'sdk'])
    args = parser.parse_args()
    workspace = tomllib.loads((ROOT / 'Cargo.toml').read_text())['workspace']['package']
    if workspace['version'] != VERSION or workspace['license'] != 'Apache-2.0' or workspace['publish']:
        raise ValueError('Check Cargo.toml metadata')
    output = ROOT / 'out' / 'preview' / VERSION / args.kind
    output.parent.mkdir(parents=True, exist_ok=True)
    if output.exists():
        raise SystemExit(f'Choose a clean build directory. Output already exists at {output}')
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        stage = Path(tmp)
        (native if args.kind == 'native' else sdk)(stage)
        sums = []
        for path in sorted(stage.iterdir()):
            with path.open('rb') as stream:
                digest = hashlib.file_digest(stream, 'sha256').hexdigest()
            sums.append(f'{digest}  {path.name}\n')
        (stage / 'SHA256SUMS').write_text(''.join(sums), encoding='ascii')
        stage.rename(output)
    print(output)
