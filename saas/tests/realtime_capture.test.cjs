// Run locally: node --test tests/realtime_capture.test.cjs
const {test}=require('node:test');
const assert=require('node:assert/strict');
const vm=require('node:vm');
const fs=require('node:fs');
const path=require('node:path');
const source=fs.readFileSync(path.join(__dirname,'../web/realtime-capture.js'),'utf8');
function capture(rate,credit=true){
 let Processor;
 const messages=[];
 const context={sampleRate:rate,ArrayBuffer,DataView,Number,Math,
  AudioWorkletProcessor:class{constructor(){this.port={postMessage:value=>messages.push(value)}}},
  registerProcessor:(_name,type)=>Processor=type};
 vm.runInNewContext(source,context);
 const processor=new Processor();
 if(credit)processor.port.onmessage({data:'credit'});
 return {processor,messages};
}
for(const rate of [16000,44100,48000,96000,192000]){
 test('exact one-second output at '+rate+' Hz',()=>{
  const {processor,messages}=capture(rate);
  let checked=0;
  for(let offset=0;offset<rate;offset+=128){
   const n=Math.min(128,rate-offset);
   assert.equal(processor.process([[new Float32Array(n).fill(0.5)]]),true);
   while(checked<messages.length){
    const frame=messages[checked++];
    assert.equal(frame.byteLength,640);
    assert.equal(new DataView(frame).getInt16(0,true),16383);
    processor.port.onmessage({data:'credit'});
   }
  }
  assert.equal(messages.length,50);
  assert.equal(processor.offset,0);
 });
}
test('overload fails instead of silently dropping frames',()=>{
 const {processor,messages}=capture(16000,false);
 assert.equal(processor.process([[new Float32Array(320)]]),false);
 assert.equal(messages[0].type,'capture_error');
 assert.equal(processor.process([[new Float32Array(320)]]),false);
 assert.equal(messages.length,1);
});
test('unsupported sample rate fails explicitly',()=>{
 const {processor,messages}=capture(8000);
 assert.equal(processor.process([[new Float32Array(128)]]),false);
 assert.equal(messages[0].type,'capture_error');
});
