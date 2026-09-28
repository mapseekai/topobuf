import { TopoBufDataset } from '@topobuf/js';
import { TopoBufWorkerPool } from '@topobuf/worker';
const get = id => document.getElementById(id);
let current, workerPool, aborter, generation = 0;
const views = [];
function stop() { generation++; aborter?.abort(); current?.close(); workerPool?.close(); current = undefined; workerPool = undefined; }
async function load(source) {
  stop(); const token = generation; views.length = 0; aborter = new AbortController(); get('status').textContent = '正在读取目录…';
  let handle;
  try {
    const options = { signal: aborter.signal };
    if (get('worker').checked) { workerPool = new TopoBufWorkerPool({ size: 2 }); options.backend = workerPool; }
    handle = await TopoBufDataset.open(source, options);
    if (token !== generation) { handle.close(); return; } current = handle;
    const meta = handle.metadata();
    get('features').textContent = meta.layers.reduce((n, l) => n + l.featureCount, 0n).toString();
    get('chunks').textContent = handle.entries().length; get('layers').textContent = meta.layers.length; get('dimensions').textContent = meta.dimensions === 3 ? 'XYZ' : 'XY';
    const select = get('layer'); select.replaceChildren();
    for (const l of meta.layers) { const option = document.createElement('option'); option.value = l.name; option.textContent = l.name; select.append(option); }
    for (let i = 0; i < handle.entries().length; i++) {
      const view = await handle.readChunk(i, { signal: aborter.signal }); if (token !== generation) return;
      views.push(view); get('status').textContent = `已解码 ${i + 1} / ${handle.entries().length} 个 Chunk`;
      // This demo caps retained decoded buffers; the SDK itself does not cache them.
      const total = views.reduce((n, c) => n + c.arcs.coordinates.byteLength + c.layers.reduce((s, l) => s + (l.geometry.coordinates?.byteLength ?? 0), 0), 0);
      if (total > 16 * 1024 * 1024) { get('status').textContent = '预览达到 16 MiB 坐标上限；停止加载后续块。'; break; }
    }
    render();
  } catch (e) { if (token === generation) get('status').textContent = `${e.name}: ${e.message}`; handle?.close(); }
}
function render() {
  const selected = get('layer').value;
  const available = views.flatMap(c => c.layers.filter(l => l.name === selected).map(l => ({ c, l })));
  const boxes = available.map(({ l }) => l.bbox).filter(Boolean); if (!boxes.length) { get('detail').textContent = '该图层为空。'; return; }
  const bounds = [Math.min(...boxes.map(b => b.min[0])), Math.min(...boxes.map(b => b.min[1])), Math.max(...boxes.map(b => b.max[0])), Math.max(...boxes.map(b => b.max[1]))];
  const canvas = get('map'), ratio = devicePixelRatio || 1; canvas.width = canvas.clientWidth * ratio; canvas.height = canvas.clientHeight * ratio;
  const ctx = canvas.getContext('2d'); ctx.scale(ratio, ratio); const width = canvas.clientWidth, height = canvas.clientHeight; ctx.clearRect(0, 0, width, height);
  const sx = Math.max(bounds[2] - bounds[0], 1e-12), sy = Math.max(bounds[3] - bounds[1], 1e-12);
  const factor = Math.min((width - 64) / sx, (height - 64) / sy);
  const xy = (x, y) => [32 + (width - 64 - sx * factor) / 2 + (x - bounds[0]) * factor, height - 32 - (height - 64 - sy * factor) / 2 - (y - bounds[1]) * factor];
  ctx.lineWidth = 2; ctx.strokeStyle = '#225acc'; ctx.fillStyle = '#11806a';
  for (const { c, l } of available) {
    const g = l.geometry;
    if (l.geometryType <= 2) for (let i = 0; i < g.coordinates.length; i += c.dimensions) { const [x, y] = xy(g.coordinates[i], g.coordinates[i + 1]); ctx.beginPath(); ctx.arc(x, y, 4, 0, Math.PI * 2); ctx.fill(); }
    else {
      const ids = new Set([...g.arcRefs].map(ref => ref >>> 1));
      for (const id of ids) { const start = c.arcs.offsets[id], end = c.arcs.offsets[id + 1]; ctx.beginPath();
        for (let i = start; i < end; i += c.dimensions) { const [x, y] = xy(c.arcs.coordinates[i], c.arcs.coordinates[i + 1]); if (i === start) ctx.moveTo(x, y); else ctx.lineTo(x, y); } ctx.stroke(); }
    }
  }
  const { c, l } = available[0]; const coords = l.geometryType <= 2 ? l.geometry.coordinates : c.arcs.coordinates;
  get('detail').textContent = JSON.stringify({ layer: l.name, rowStart: l.rowStart.toString(), geometryType: l.geometryType,
    coordinates: coords.constructor.name, sampleBits: [...new BigUint64Array(coords.buffer, coords.byteOffset, Math.min(coords.length, 6))].map(n => '0x' + n.toString(16).padStart(16, '0')),
    columns: l.columns.map(c => ({ name: c.name, type: c.type, array: c.values.constructor.name })) }, null, 2);
}
get('load').onclick = () => load(get('url').value);
get('file').onchange = e => { const file = e.target.files[0]; if (file) load(file); };
get('cancel').onclick = () => { stop(); get('status').textContent = '已取消并释放解码器。'; };
get('layer').onchange = render; window.addEventListener('resize', render); window.addEventListener('pagehide', stop);
