import { spawnSync } from 'node:child_process';
import { readFileSync, mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
const root = fileURLToPath(new URL('../', import.meta.url));
const cargo = readFileSync(resolve(root, 'crates/topobuf-wasm/Cargo.toml'), 'utf8');
const version = /wasm-bindgen\s*=\s*"=([^"]+)"/.exec(cargo)?.[1];
if (!version) throw new Error('Missing pinned wasm-bindgen version');
const ext = process.platform === 'win32' ? '.exe' : '';
const candidates = [process.env.WASM_BINDGEN, resolve(root, `.tools/bin/wasm-bindgen${ext}`), `wasm-bindgen${ext}`].filter(Boolean);
const bindgen = candidates.find(cmd => {
  const p = spawnSync(cmd, ['--version'], { encoding: 'utf8' });
  return p.status === 0 && p.stdout.trim() === `wasm-bindgen ${version}`;
});
if (!bindgen) throw new Error(`Install matching tool: cargo install wasm-bindgen-cli --version ${version} --locked --root .tools`);
function run(command, args, env = process.env) {
  const p = spawnSync(command, args, { cwd: root, stdio: 'inherit', env });
  if (p.error) throw p.error;
  if (p.status !== 0) process.exit(p.status ?? 1);
}
const flags = `${process.env.CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS ?? ''} -C link-arg=--max-memory=536870912`;
run('cargo', ['build', '--locked', '--release', '-p', 'topobuf-wasm', '--target', 'wasm32-unknown-unknown'], {
  ...process.env, CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS: flags,
});
mkdirSync(resolve(root, 'packages/topobuf-js/wasm'), { recursive: true });
run(bindgen, ['--target', 'web', '--out-dir', 'packages/topobuf-js/wasm', '--out-name', 'topobuf_wasm', 'target/wasm32-unknown-unknown/release/topobuf_wasm.wasm']);
