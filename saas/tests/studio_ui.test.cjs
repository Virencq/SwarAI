const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const vm=require('node:vm');
const html=fs.readFileSync(path.join(__dirname,'../web/index.html'),'utf8');
const js=[...html.matchAll(/<script(?:\s[^>]*)?>([\s\S]*?)<\/script>/gi)].map(m=>m[1]).join('\n');
const ids=[...html.matchAll(/\bid="([^"]+)"/g)].map(m=>m[1]);
const pages=[...html.matchAll(/data-studio-page="([^"]+)"/g)].map(m=>m[1]);
const nav=[...html.matchAll(/data-page="([^"]+)"/g)].map(m=>m[1]);

test('studio preserves unique DOM IDs and includes each tool in its navigation',()=>{
  assert.equal(ids.length,new Set(ids).size);
  assert.deepEqual([...pages].sort(),['access','realtime','runtime','stt','tts']);
  assert.deepEqual([...nav].sort(),[...pages].sort());
  for(const m of js.matchAll(/\$\(["']([^"']+)["']\)/g))assert.ok(ids.includes(m[1]),m[1]);
  for(const name of ['ttsFormat','ttsSpeed','ttsCache','metricCache','metricTts','rtStop'])assert.ok(ids.includes(name));
  assert.doesNotThrow(()=>new vm.Script(js));
});

const code=js.slice(js.indexOf('function previewWav('),js.indexOf("\n$('ttsSample')"));
const previewWav=vm.runInNewContext(code+'\npreviewWav;',{ArrayBuffer,Uint8Array,DataView,Error});
test('G.711 preview correctly decodes known silence and full-scale samples',()=>{
  const view=new DataView(previewWav(Uint8Array.from([255,127,0,128]).buffer,'ulaw',8000));
  assert.equal(view.getUint32(24,true),8000);
  assert.equal(view.getUint32(40,true),8);
  assert.deepEqual([44,46,48,50].map(i=>view.getInt16(i,true)),[0,0,-32124,32124]);
});
test('PCM preview preserves signed little-endian bytes and sample rate',()=>{
  const raw=Uint8Array.from([1,2,3,4]).buffer;
  const view=new DataView(previewWav(raw,'pcm',16000));
  assert.equal(view.getUint32(24,true),16000);
  assert.deepEqual([...new Uint8Array(view.buffer,44)],[1,2,3,4]);
  assert.throws(()=>previewWav(Uint8Array.from([1]).buffer,'pcm',8000));
  assert.throws(()=>previewWav(raw,'pcm',1234));
  assert.equal(previewWav(raw,'wav'),raw);
});
