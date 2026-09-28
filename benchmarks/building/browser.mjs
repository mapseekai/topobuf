import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {chromium} from '@playwright/test';
import {build} from '../../out/benchmark-building/tools/node_modules/esbuild/lib/main.js';
const root=fileURLToPath(new URL('../../',import.meta.url));
const out=path.join(root,'out/benchmark-building');
await build({entryPoints:[path.join(root,'benchmarks/building/browser-entry.mjs')],bundle:true,format:'esm',platform:'browser',target:'es2022',outfile:path.join(out,'browser-bundle.js'),logLevel:'warning'});
const files={geojson:'building.geojson',topojson:'building.topojson','topojson-exact':'topojson-exact.topojson',
  flatgeobuf:'flatgeobuf.fgb','flatgeobuf-noindex':'flatgeobuf-noindex.fgb',geoarrow:'geoarrow.arrow',
  'topobuf-none':'topobuf-none.topobuf','topobuf-zstd':'topobuf-zstd.topobuf',
  'topobuf-gzip':'topobuf-gzip.topobuf','topobuf-brotli':'topobuf-brotli.topobuf'};
const server=http.createServer((req,res)=>{
  const url=new URL(req.url,'http://localhost');let file,mime='application/octet-stream';
  if(url.pathname==='/'){res.setHeader('Content-Type','text/html');res.end('<script type="module" src="/bundle.js"></script>');return;}
  if(url.pathname==='/bundle.js'){file=path.join(out,'browser-bundle.js');mime='text/javascript';}
  else if(url.pathname==='/topobuf.wasm'){file=path.join(root,'packages/topobuf-js/wasm/topobuf_wasm_bg.wasm');mime='application/wasm';}
  else if(url.pathname.startsWith('/data/')){const name=url.pathname.slice(6);if(Object.values(files).includes(name))file=path.join(out,name);}
  if(!file||!fs.existsSync(file)){res.statusCode=404;res.end();return;}
  res.setHeader('Content-Type',mime);res.setHeader('Content-Length',fs.statSync(file).size);
  res.setHeader('Cache-Control','no-store');fs.createReadStream(file).pipe(res);
});
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
const base=`http://127.0.0.1:${server.address().port}`;
const browser=await chromium.launch({headless:true,args:['--js-flags=--expose-gc']});
const results=[];
try{
  // Different order from Node; one active measurement at a time.
  const order=['geoarrow','topobuf-zstd','geojson','flatgeobuf','topojson-exact','topobuf-none','topojson','flatgeobuf-noindex','topobuf-brotli','topobuf-gzip'];
  for(const name of order){
    const context=await browser.newContext();const page=await context.newPage();
    page.setDefaultTimeout(120000);
    try{
      await page.goto(base);await page.waitForFunction(()=>window.ready===true);
      const result=await page.evaluate(async({name,url})=>window.runBenchmark(name,url,7),{name,url:`${base}/data/${files[name]}`});
      results.push({...result,browser:browser.version()});
      fs.writeFileSync(path.join(out,'browser-results.json'),JSON.stringify(results,null,2));
      console.log(name,JSON.stringify(result.view_ms),JSON.stringify(result.full_ready_ms));
    }catch(e){console.error('FAILED',name,String(e));throw e;}
    finally{await context.close();}
  }
}finally{await browser.close();await new Promise(resolve=>server.close(resolve));}
console.log('BROWSER_COMPLETE',browser.version());
