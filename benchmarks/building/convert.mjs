import fs from 'node:fs';
import { performance } from 'node:perf_hooks';
import { topology } from '../../out/benchmark-building/tools/node_modules/topojson-server/dist/topojson-server.js';
const [mode, input, output] = process.argv.slice(2);
const start = performance.now();
const bytes = fs.readFileSync(input); const readEnd = performance.now();
const parsed = JSON.parse(bytes.toString('utf8')); const parseEnd = performance.now();
// CRS84 is longitude/latitude. No coordinate transformation is performed.
if (parsed.crs && parsed.crs.properties?.name !== 'urn:ogc:def:crs:OGC:1.3:CRS84') throw new Error('Unexpected source CRS');
const { crs, ...source } = parsed;
const value = mode === 'geojson' ? source : topology({ building: source }, 0);
if (value.transform) throw new Error('Quantization is forbidden');
const encoded = JSON.stringify(value); const encodeEnd = performance.now();
fs.writeFileSync(output, encoded); const end = performance.now();
console.log(JSON.stringify({ mode, read_ms: readEnd-start, parse_ms: parseEnd-readEnd,
  encode_ms: encodeEnd-parseEnd, write_ms: end-encodeEnd, total_ms: end-start,
  bytes: Buffer.byteLength(encoded), arcs: value.arcs?.length,
  process_peak_rss_kib: process.resourceUsage().maxRSS }));
