// Blender exports one indexed mesh. Pose wings, tail and fabric on the GPU
// without CPU skinning or per-frame geometry uploads.
const shader = `
struct Varying {
  @builtin(position) clip: vec4f,
  @location(0) normal: vec3f,
  @location(1) color: vec3f,
  @location(2) uv: vec2f,
  @location(3) @interpolate(flat) part: i32,
  @location(4) pos: vec3f,
};
@group(0) @binding(0) var<uniform> anim: vec4f;
fn rot(v:vec2f,a:f32)->vec2f {
  let s=sin(a); let c=cos(a);
  return vec2f(v.x*c-v.y*s,v.x*s+v.y*c);
}
@vertex fn vert(@location(0) bind:vec3f,@location(1) attr:vec4i,
                @location(2) color:vec4f,@location(3) uv:vec2f)->Varying{
  let t=anim.x;
  let beat=t*4.4;
  let part=attr.w;
  var p=bind;
  var n=vec3f(attr.xyz)/127.;
  if part==4 {
    let side=sign(p.z);
    let span=max(0.,abs(p.z)-22.);
    let wrist=smoothstep(50.,219.,span);
    let angle=.46+1.05*cos(beat-wrist*.65)-.12*wrist;
    let q=rot(vec2f(p.y-237.,span),angle);
    let nn=rot(vec2f(n.y,n.z*side),angle);
    p=vec3f(p.x-span*(.38+.115*sin(beat-.6)),237.+q.x,side*(22.+q.y));
    n=vec3f(n.x,nn.x,nn.y*side);
  } else if part==5 {
    p.y+=uv.x*(sin(beat-.7)*11.+6.);
    p.z+=uv.x*6.*cos(beat-.4);
  } else if part>=7 {
    let u=uv.x;
    let phase=9.*u-beat+f32(part-7)*1.5;
    let a=.87*sin(phase-.7);
    let fold=rot(vec2f(p.y-214.,p.z-60.),a);
    p.y=215.+fold.x+u*(25.*sin(phase)-select(15.,51.,part==8));
    p.z=62.+fold.y+u*(14.*cos(phase)+42.+.28*(392.-p.x));
    n=vec3f(n.x,rot(n.yz,a));
  }
  let yaw=.34+.06*sin(beat-.48);
  let pitch=.07*sin(beat-.75);
  let turn=rot(vec2f(p.x-299.,p.z),yaw);
  let bank=rot(vec2f(p.y-225.,turn.y),-.135);
  let xy=rot(vec2f(turn.x,bank.x),pitch);
  let tn=rot(n.xz,yaw);
  let bn=rot(vec2f(n.y,tn.y),-.135);
  n=vec3f(rot(vec2f(tn.x,bn.x),pitch),bn.y);
  let w=1.-bank.y/1560.;
  let center=vec2f(.03,-.025-.043*cos(beat-.6));
  let clip=vec4f(xy/vec2f(328.,-246.)+center*w,(.5-bank.y/880.)*w,w);
  return Varying(clip,n,color.rgb,uv,part,bind);
}
@fragment fn frag(i:Varying)->@location(0) vec4f{
  var n=normalize(i.normal);
  if n.z<0. {n=-n;}
  let uv=i.uv;
  let part=i.part;
  let light=normalize(vec3f(-.38,-.78,.55));
  let rim=pow(1.-abs(n.z),3.);
  let silk=part>=6;
  let key=dot(n,light);
  let shine=pow(max(dot(n,normalize(light+vec3f(0,0,1))),0.),select(14.,39.,silk));
  var base=i.color;
  var ao=1.;
  if part==0 {
    // Soft contact below the scarf, folded wing and shoulder.
    let neck=(i.pos.xy-vec2f(421,246))/vec2f(64,32);
    ao-=.15*exp(-dot(neck,neck));
    let chest=(i.pos.xy-vec2f(318,265))/vec2f(70,24);
    ao-=.12*exp(-dot(chest,chest));
  }
  if part==4 || part==5 {
    let shaft=abs(uv.y-.5)*2.;
    let vane=1.-smoothstep(.01,.045,shaft);
    let edge=smoothstep(.58,1.,shaft);
    let grain=sin(uv.x*158.-shaft*11.)*.009;
    ao*=.966+.03*uv.x-.05*edge+grain+.037*vane;
    if i.pos.z<0. && part==4 {ao*=.86;}
    if part==4 {ao*=.955+.045*uv.x;}
  }
  let soft=.81+.22*key;
  var rgb=base*vec3f(soft,soft+.004,soft+.032)*ao+vec3f(.055*shine+.098*rim);
  rgb+=vec3f(.049,.023,.028)*max(n.y,0.);
  if silk {
    rgb=base*(.71+.39*key)+vec3f(.21,.092,.097)*shine+vec3f(.17,.045,.035)*rim;
  }
  if part==2 {rgb=base*(.6+.22*key)+.3*shine;}
  if part==3 {rgb=vec3f(1.);}
  return vec4f(rgb,1.);
}`;

export async function flightLayer({device,format},clock) {
  const response=await fetch(new URL('./flight.bin',import.meta.url));
  if(!response.ok)throw Error('Flight mesh HTTP '+response.status);
  const mesh=await response.arrayBuffer();
  const [vertices,indices]=new Uint32Array(mesh,0,2);
  if(8+vertices*24+indices*4!==mesh.byteLength)throw Error('Invalid flight mesh');
  const module=device.createShaderModule({code:shader});
  const pipeline=await device.createRenderPipelineAsync({
    layout:'auto',
    vertex:{module,entryPoint:'vert',buffers:[{arrayStride:24,attributes:[
      {shaderLocation:0,offset:0,format:'float32x3'},
      {shaderLocation:1,offset:12,format:'sint8x4'},
      {shaderLocation:2,offset:16,format:'unorm8x4'},
      {shaderLocation:3,offset:20,format:'unorm16x2'}]}]},
    fragment:{module,entryPoint:'frag',targets:[{format}]},
    multisample:{count:4},
    depthStencil:{format:'depth32float',depthWriteEnabled:true,depthCompare:'less'}
  });
  const bytes=device.createBuffer({size:mesh.byteLength,usage:GPUBufferUsage.VERTEX|GPUBufferUsage.INDEX|GPUBufferUsage.COPY_DST});
  device.queue.writeBuffer(bytes,0,mesh);
  const motion=device.createBuffer({size:16,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST});
  const group=device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries:[{binding:0,resource:{buffer:motion}}]});
  const data=new Float32Array(4);
  return {
    draw(pass){
      data[0]=clock();
      device.queue.writeBuffer(motion,0,data);
      pass.setPipeline(pipeline);
      pass.setBindGroup(0,group);
      pass.setVertexBuffer(0,bytes,8,vertices*24);
      pass.setIndexBuffer(bytes,'uint32',8+vertices*24);
      pass.drawIndexed(indices);
    },
    destroy(){bytes.destroy();motion.destroy()}
  };
}
