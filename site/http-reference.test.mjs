import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {renderHttpBenchmark} from './cli-benchmarks.mjs';
import {markdown} from './reference.mjs';

const read = file => readFileSync(new URL('../'+file,import.meta.url),'utf8').replaceAll('\r','');
const easy = read('std/native_easy_http.mika');
const raw = read('std/native_http.mika');
const loader = read('crates/astra-vm/src/loader.rs');
const exportsFor = file => loader.split('std/'+file+'.mika"),')[1].split('],')[0];
const plain = text => text.replace(/\[([^\]]+)\]\([^)]+\)/g,'$1');

for (const locale of ['en','pt-br']) {
  const url = '/mikasa/docs/'+(locale==='en'?'':'pt-br/')+'native-buffer/';
  const classes = read('docs/'+locale+'/native-http-classes.md');
  const abi = read('docs/'+locale+'/native_services_http.md');

  test(locale+' HTTP tables cover every class method, its arguments and return type',()=>{
    const matches = [...easy.matchAll(/^class (\w+) \{([\s\S]*?)^\}/gm)];
    assert.equal(matches.length,4);
    for (const [,name,body] of matches) {
      const section = plain(classes.split('## '+name+'\n')[1].split('\n##')[0]);
      const methods = [...body.matchAll(/^    (static )?(\w+) (\w+)\(([^)]*)\) \{/gm)];
      assert.ok(methods.length);
      for (const [,isStatic,ret,method,args] of methods) {
        const sig = '| '+(isStatic?name+'::':'')+method+'('+args+') | '+ret+' | ';
        const rows = section.split('\n').filter(line=>line.startsWith(sig));
        assert.equal(rows.length,1,sig);
        assert.ok(rows[0].slice(sig.length).trim().length>10,sig);
      }
    }
  });

  test(locale+' HTTPS example and TLS type links match the public API',()=>{
    const html=markdown(classes,locale);
    const tls=read('docs/'+locale+'/native-tls-classes.md');
    const href='/mikasa/docs/'+(locale==='en'?'':'pt-br/')+'native-tls-classes/#tlsconfig';
    assert.ok(html.includes('<a href="'+href+'">TlsConfig</a>'));
    assert.ok(tls.includes('## TlsConfig'));
    assert.ok(tls.includes('TlsConfig::server_pem('));
    assert.ok(classes.includes(read('examples/native/https_server.mika').trim()));
    assert.ok(classes.includes('query_request(url: &str)'));
  });

  test(locale+' HTTP helpers and raw functions appear in the loader and reference',()=>{
    for(const [source,file] of [[easy,'native_easy_http'],[raw,'native_http']]){
      const functions = [...source.matchAll(/^func int ((http_\w+)\([^)]*\))/gm)];
      assert.ok(functions.length);
      for(const [,signature,name] of functions){
        assert.ok(exportsFor(file).includes('"'+name+'"'),name);
        assert.ok(plain(abi).includes(signature),signature);
      }
    }
  });

  test(locale+' type links resolve inside signatures and leave code blocks alone',()=>{
    for(const doc of [classes,abi]){
      const html = markdown(doc,locale);
      const rows = html.match(/<tr>.*?<\/tr>/g).filter(row=>row.includes(': Buffer') || row.includes('>Buffer</a>'));
      assert.ok(rows.length);
      for(const row of rows) assert.ok(row.includes('<a href="'+url+'">Buffer</a>'),row);
    }
    const example = 'send(data: Buffer) -> HttpResponse';
    const html = markdown('`'+example+'`',locale);
    assert.ok(html.includes('<a href="'+url+'">Buffer</a>'));
    assert.ok(html.includes('native-http-classes/#httpresponse'));
    assert.ok(!markdown('```mika\n'+example+'\n```',locale).includes('<a '));
    assert.ok(!markdown('f(data: BufferView)',locale).includes('<a '));
  });
}

test('HTTP chart recomputes the medians and rejects missing samples and historical data',()=>{
  const data = JSON.parse(read('docs/benchmarks/http1-2026-12-27.json'));
  for (const pt of [false,true]) {
    const html = renderHttpBenchmark(data,pt);
    const labels={'Mikasa Precise':pt?'Mikasa · Rust gerado':'Mikasa · generated Rust','Mikasa Astra VM':'Astra VM'};
    for(const name of Object.keys(data.executables)) assert.ok(html.includes(labels[name]??name));
    assert.ok(!html.includes('Precise'));
    assert.ok(html.indexOf('Mikasa Native AOT')<html.indexOf('Astra VM'));
  }
  assert.throws(()=>renderHttpBenchmark({...data,reference_only:true}),/Invalid HTTP receipt/);
  const row = data.cases['4096'];
  const sample = row.runs['Mikasa Native AOT'][0];
  const guest = sample.guest_elf;
  delete sample.guest_elf;
  assert.throws(()=>renderHttpBenchmark(data),/native guest/);
  sample.guest_elf = guest;
  row.median_ns['C libcurl']++;
  assert.throws(()=>renderHttpBenchmark(data),/median/);
  row.runs['Mikasa Precise'].pop();
  assert.throws(()=>renderHttpBenchmark(data),/samples/);
});

test('secure HTTP tables verify the server, protocol and all per-run executables',()=>{
  const data=['http1-2026-12-27','http2-2026-12-30','http3-2026-12-27'].map(n=>JSON.parse(read('docs/benchmarks/'+n+'.json')));
  for(const old of ['http2-2026-12-27','http2-repeat-2026-12-30'])assert.throws(()=>renderHttpBenchmark(JSON.parse(read('docs/benchmarks/'+old+'.json'))),/Invalid HTTP receipt/);
  for(const pt of [false,true]){
    const html=renderHttpBenchmark(data,pt);
    for(const anchor of ['http-loopback','http2-loopback','http3-loopback'])assert.ok(html.includes('id="'+anchor+'"'));
    assert.equal((html.match(/Blood Reactor/g)||[]).length,1);
    assert.ok((html.match(/<td><strong>/g)||[]).length>=9);
    assert.ok(html.includes(pt?'Latência do AOT nativo':'Native AOT latency'));
    assert.ok(html.includes('libcurl-impersonate'));
  }
  assert.throws(()=>renderHttpBenchmark([data[0],data[2]]),/Wrong HTTP protocol/);
  data[1].single_connection=false;
  assert.throws(()=>renderHttpBenchmark(data),/Invalid secure/);
});
