// Offline UI sound renderer. Adapted from Kit Langton's Visual Effect
// TaskSounds.ts (MIT, see assets/effect-sounds-LICENSE.txt). One gesture
// per event. Only PCM is deployed, with no client-side synth or CDN.
// In a scratch directory install tone@15.1.22 and playwright-core@1.56.1.
// node site/generate-effect-ui-sounds.mjs /path/to/scratch /path/to/chromium
import {createRequire} from 'node:module';
import {resolve} from 'node:path';
import {writeFile} from 'node:fs/promises';
const require=createRequire(resolve(process.argv[2],'package.json'));
const browser=await require('playwright-core').chromium.launch({executablePath:process.argv[3]});
const rate=24000;
// Oscillator, ADSR, frequency, gate, velocity, rendered length, peak.
const cues={
 click:['triangle',[.001,.05,0,.05],784,.125,.6,.18,.14],
 run:['sine',[.002,.08,0,.1],130.813,.0625,.25,.14,.16],
 success:['triangle',[.02,.3,.1,1.2],261.626,.5,1,.95,.23],
 failure:['sawtooth',[.02,.4,.1,.8],65.406,.5,.65,.78,.18],
 fatal:['fatsawtooth10',[.01,.5,.3,1.5],155.563,.0625,.45,.59,.15],
};
try{
 const page=await browser.newPage();
 await page.addScriptTag({path:resolve(process.argv[2],'node_modules/tone/build/Tone.js')});
 for(const [kind,params] of Object.entries(cues)){
  const data=await page.evaluate(async ([rate,[type,[attack,decay,sustain,release],hz,gate,velocity,duration]])=>{
   // Stable impulse response and oscillator phases between rebuilds.
   let seed=4729;
   Math.random=()=>((seed=Math.imul(seed,1664525)+1013904223>>>0)/4294967296);
   const out=await Tone.Offline(async ()=>{
    const level=new Tone.Volume(-12).toDestination();
    const fx=(type.startsWith('fat')?new Tone.Distortion({distortion:.8,wet:1}):new Tone.Reverb({decay:2.5,wet:.3})).connect(level);
    await fx.ready;
    const synth=new Tone.Synth({oscillator:{type},envelope:{attack,decay,sustain,release}}).connect(fx);
    synth.triggerAttackRelease(hz,gate,0,velocity);
   },duration,1,rate);
   return Array.from(out.getChannelData(0));
  },[rate,params]);
  const pcm=Buffer.alloc(data.length*2+44);
  pcm.write('RIFF');pcm.writeUInt32LE(pcm.length-8,4);pcm.write('WAVEfmt ',8);
  pcm.writeUInt32LE(16,16);pcm.writeUInt16LE(1,20);pcm.writeUInt16LE(1,22);
  pcm.writeUInt32LE(rate,24);pcm.writeUInt32LE(rate*2,28);
  pcm.writeUInt16LE(2,32);pcm.writeUInt16LE(16,34);pcm.write('data',36);
  pcm.writeUInt32LE(pcm.length-44,40);
  const peak=Math.max(...data.map(Math.abs));
  if(!(peak>0))throw Error('Empty cue '+kind);
  const gain=params.at(-1)*32767/peak;
  data.forEach((v,i)=>pcm.writeInt16LE(Math.round(v*gain*Math.min(1,i/12,(data.length-i-1)/(rate*.045))),44+2*i));
  await writeFile(new URL('./assets/effect-ui-'+kind+'.wav',import.meta.url),pcm);
  console.log(kind,pcm.length);
 }
}finally{await browser.close()}
