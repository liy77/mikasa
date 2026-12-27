import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';

test('playground exposes all browser-supported Image methods and explicitly excludes host-only advanced codecs',async()=>{
 const source=await readFile(new URL('../std/native_easy_image.mika',import.meta.url),'utf8');
 const editor=await readFile(new URL('./assets/image-playground.js',import.meta.url),'utf8');
 const start=source.indexOf('\nclass Image {');
 const next=source.indexOf('\nclass ',start+1);
 const imageClass=source.slice(start,next<0?undefined:next);
 assert.ok(imageClass.startsWith('\nclass Image {'),'Image class exists');
 const expected=[...imageClass.matchAll(/^    (?:static )?(?:Image|ImageInfo|Bitmap|int|bool|str|Buffer|void) (\w+)\(/gm)].map(match=>match[1]);
 const nativeOnly=new Set(['open_fit','inspect','render_svg','open_svg','save_with','encode_with','convert','from_bitmap','to_bitmap','gamma','levels','channel','equalize_rgb']);
 const markup=await readFile(new URL('./image-playground.mjs',import.meta.url),'utf8');
 assert.equal(markup.split('Image.open_fit').length,3,'open_fit scope in both languages');
 assert.ok(markup.includes('Advanced typed codecs')&&markup.includes('Codecs tipados avançados')&&markup.includes('Bitmap')&&markup.includes('gamma, levels, channel and equalize_rgb')&&markup.includes('gamma, levels, channel e equalize_rgb'),'native-only scope disclosed in both languages');
 const registry=editor.match(/export const methods = \[([\s\S]*?)^\];/m)?.[1];
 assert.ok(registry,'method registry exists');
 const actual=new Set([...registry.matchAll(/\['(\w+)','(?:input|effect|layer|inspect|mutate|binary|export)'/g)].map(match=>match[1]));
 for(const method of expected)assert.ok(actual.has(method)||nativeOnly.has(method),`missing Image.${method}`);
 for(const method of nativeOnly)assert.ok(expected.includes(method)&&!actual.has(method),`native-only classification for Image.${method}`);
 assert.equal(actual.size+nativeOnly.size,expected.length,'no phantom image methods');

});

test('browser WebAssembly executes the real image kernel and each codec',async()=>{
 const bytes=await readFile(new URL('./assets/image-playground.wasm',import.meta.url));
 const {instance}=await WebAssembly.instantiate(bytes);const e=instance.exports;
 const out=()=>new Uint8Array(e.memory.buffer,e.img_output_ptr(),e.img_output_len()).slice();
 const image=e.img_create(2n,1n,0xff0000ffn);assert.ok(image>0n);
 assert.equal(e.img_set_pixel(image,1n,0n,0x0000ffffn),0n);
 const reversed=e.img_apply(image,10n,0n,0n,0n,0n,0n,0);assert.ok(reversed>0n);assert.equal(e.img_pixel(reversed,0n,0n),0x0000ffffn);
 const rotated=e.img_apply(image,22n,0n,1n,0n,0n,0n,90);assert.equal(e.img_width(rotated),1n);assert.equal(e.img_height(rotated),2n);
 const gray=e.img_apply(image,15n,0n,0n,0n,0n,0n,0);assert.equal(e.img_pixel(gray,0n,0n),0x4d4d4dffn);
 const inverted=e.img_apply(image,16n,0n,0n,0n,0n,0n,0);assert.equal(e.img_pixel(inverted,0n,0n),0x00ffffffn);
 const mask=e.img_create(2n,1n,0xffffffffn);assert.ok(mask>0n);
 const masked=e.img_apply(image,24n,mask,0n,0n,0n,0n,0);assert.equal(e.img_pixel(masked,0n,0n),0xff0000ffn);
 for(const [format,signature] of [[0,[137,80,78,71]],[90,[255,216]],[101,[66,77]],[102,[82,73,70,70]],[103,[71,73,70,56]]]){
  assert.ok(e.img_encode(image,BigInt(format))>0n,`encode ${format}`);const encoded=out();assert.deepEqual([...encoded.slice(0,signature.length)],signature);
  const ptr=e.img_alloc(encoded.length);assert.ok(ptr>0);new Uint8Array(e.memory.buffer,ptr,encoded.length).set(encoded);
  const decoded=e.img_decode();assert.ok(decoded>0n,`decode ${format}`);assert.equal(e.img_width(decoded),2n);assert.equal(e.img_height(decoded),1n);e.img_close(decoded);
 }
 assert.ok(e.img_read_rgba(image,0,8)>0n);assert.deepEqual([...out()],[255,0,0,255,0,0,255,255]);
 assert.equal(e.img_close(image),0n);assert.ok(e.img_status(image)<0n);e.img_reset();
});
