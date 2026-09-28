import { TopoBufDataset, isValid, visitArc } from '@topobuf/js';
import type { Input } from '@topobuf/js';
import { TopoBufWorkerPool } from '@topobuf/worker';
import sampleUrl from '../../tests/browser/fixtures/zstd.topobuf?url';
const el = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const status = el('status'); const layers = el<HTMLSelectElement>('layers'); const cancel = el<HTMLButtonElement>('cancel');
const canvas = el<HTMLCanvasElement>('canvas'); const drawButton = el<HTMLButtonElement>('draw');
let dataset: TopoBufDataset | undefined; let pool: TopoBufWorkerPool | undefined; let controller: AbortController | undefined;
function message(text: string, error = false) { status.textContent = text; status.classList.toggle('error', error); }
function release() { controller?.abort(); dataset?.close(); pool?.close(); dataset = undefined; pool = undefined; }
async function open(input: Input) {
  release(); const signal = (controller = new AbortController()).signal; cancel.disabled = false; drawButton.disabled = true;
  message('读取目录与初始化解码器…');
  let own: TopoBufDataset | undefined; const ownPool = el<HTMLSelectElement>('backend').value === 'worker' ? new TopoBufWorkerPool({ size: 2 }) : undefined;
  pool = ownPool;
  try {
    own = await TopoBufDataset.open(input, { backend: ownPool, signal });
    if (signal.aborted) { own.close(); ownPool?.close(); return; }
    dataset = own; layers.replaceChildren();
    for (const l of own.metadata().layers) { const o = document.createElement('option'); o.value = String(l.id); o.textContent = `${l.name} · ${l.featureCount} 个要素`; layers.append(o); }
    el('metadata').textContent = JSON.stringify(own.metadata(), (_, v) => typeof v === 'bigint' ? v.toString() : v, 2);
    el('metrics').textContent = `${own.fileSize.toLocaleString()} 字节 · ${own.entries().length} 个 Chunk · ${own.metadata().dimensions} 维`;
    drawButton.disabled = own.metadata().layers.length === 0;
    message(`目录已加载。${own.metadata().layers.length} 个图层；尚未展开要素对象。`);
    if (!drawButton.disabled) await draw();
  } catch (e) { own?.close(); ownPool?.close(); if (!signal.aborted) message(String(e), true); }
  finally { if (controller?.signal === signal) cancel.disabled = true; }
}
async function draw() {
  const own = dataset; if (!own) return;
  controller?.abort(); const signal = (controller = new AbortController()).signal; cancel.disabled = false;
  const id = Number(layers.value); const b = own.metadata().bbox; let drawn = 0; let chunks = 0;
  const dpr = Math.min(window.devicePixelRatio || 1, 2); canvas.width = Math.round(canvas.clientWidth * dpr); canvas.height = Math.round(canvas.clientHeight * dpr);
  const ctx = canvas.getContext('2d')!; ctx.scale(dpr, dpr); ctx.clearRect(0, 0, canvas.width, canvas.height);
  const width = canvas.clientWidth; const height = canvas.clientHeight;
  const x0 = b?.min[0] ?? 0; const y0 = b?.min[1] ?? 0; const sx = (b?.max[0] ?? 1) - x0 || 1; const sy = (b?.max[1] ?? 1) - y0 || 1;
  const screen = (a: Float64Array, i: number) => [30 + (a[i]! - x0) / sx * (width - 60), height - 30 - (a[i + 1]! - y0) / sy * (height - 60)] as const;
  try {
    for await (const chunk of own.readChunks({ signal })) {
      chunks++; const l = chunk.layers.find(l => l.id === id); if (!l) continue;
      const g = l.geometry; ctx.strokeStyle = '#2067a0'; ctx.fillStyle = '#d16b36'; ctx.lineWidth = 1.7;
      const path = (start: number, end: number) => {
        let first = true; ctx.beginPath();
        for (let i = start; i < end; i++) visitArc(chunk, g.arcRefs[i]!, (a, offset) => {
          if (++drawn > 250000) throw new Error('达到演示绘图预算；原始文件与坐标未被修改。');
          const [x, y] = screen(a, offset); if (first) { ctx.moveTo(x, y); first = false; } else ctx.lineTo(x, y);
        }, i !== start);
        ctx.stroke();
      };
      for (let row = 0; row < l.featureCount; row++) {
        if (!isValid(l.validity, row)) continue;
        if (l.geometryType === 3) path(g.offsets[row]!, g.offsets[row + 1]!);
        else for (let i = g.offsets[row]!; i < g.offsets[row + 1]!; i++) {
          if (l.geometryType <= 2) {
            if (++drawn > 250000) throw new Error('达到演示绘图预算。');
            const [x,y] = screen(g.coordinates, i * chunk.dimensions); ctx.beginPath(); ctx.arc(x,y,3.5,0,Math.PI*2); ctx.fill();
          } else if (l.geometryType === 4) path(g.partOffsets[i]!, g.partOffsets[i + 1]!);
          else if (l.geometryType === 5) path(g.ringOffsets[i]!, g.ringOffsets[i + 1]!);
          else for (let j = g.polygonOffsets[i]!; j < g.polygonOffsets[i + 1]!; j++) path(g.ringOffsets[j]!, g.ringOffsets[j + 1]!);
        }
      }
      message(`已读取 ${chunks} 个 Chunk，绘制 ${drawn} 个坐标。`);
      await new Promise(resolve => requestAnimationFrame(resolve));
    }
    message(`完成：${chunks} 个 Chunk，${drawn} 个坐标；缓存 ${own.cacheStats.bytes.toLocaleString()} 字节。`);
  } catch (e) { if (!signal.aborted) message(String(e), true); }
  finally { if (controller?.signal === signal) cancel.disabled = true; }
}
el('open').onclick = () => { const url = el<HTMLInputElement>('url').value.trim(); if (url) void open(url); };
el('sample').onclick = () => { el<HTMLInputElement>('url').value = sampleUrl; void fetch(sampleUrl).then(r => { if (!r.ok) throw new Error(`样例 HTTP ${r.status}`); return r.blob(); }).then(open).catch(e => message(String(e), true)); };
el<HTMLInputElement>('file').onchange = e => { const file = (e.target as HTMLInputElement).files?.[0]; if (file) void open(file); };
drawButton.onclick = () => void draw();
cancel.onclick = () => { controller?.abort(); message('操作已取消。'); cancel.disabled = true; };
window.addEventListener('pagehide', release);
