// A deliberately small, non-executing parser for straight-line @uikit code.
// No eval, JS bridge, filesystem, network requests, arbitrary MUI, or callbacks.
// The result is a trusted MUI document for the existing Mocida WASM form host.
export class UIKitSyntaxError extends Error {
  constructor(code, line=1, column=1, detail='') {
    super(code + (detail ? ': '+detail : '')+' ('+line+':'+column+')');
    this.code=code; this.line=line; this.column=column; this.detail=detail;
  }
}
const bytes=s=>new TextEncoder().encode(s).length;
export const MAX_SOURCE_BYTES=16384;
const MAX_ENTRIES=64, MAX_DEPTH=6;
const own=(o,k)=>Object.prototype.hasOwnProperty.call(o,k);
function lex(source){
  if(typeof source!=='string'||bytes(source)>MAX_SOURCE_BYTES)throw new UIKitSyntaxError('sourceLimit');
  if(source.includes('\0'))throw new UIKitSyntaxError('badToken');
  const out=[];let i=0,line=1,column=1;
  const consume=text=>{for(const c of text){if(c==='\n'){line++;column=1}else column++}i+=text.length};
  while(i<source.length){
    const rest=source.slice(i), ch=rest[0], pos={line,column};
    if(/\s/u.test(ch)){consume(ch);continue}
    if(rest.startsWith('//')){consume(rest.match(/^\/\/[^\r\n]*/)[0]);continue}
    if(rest.startsWith('/*')){
      const end=rest.indexOf('*/',2);if(end<0)throw new UIKitSyntaxError('unterminatedComment',line,column);
      consume(rest.slice(0,end+2));continue;
    }
    if(ch==='"'){
      const match=/^"(?:[^"\\\r\n]|\\["\\/bfnrt]|\\u[0-9a-fA-F]{4})*"/u.exec(rest);
      if(!match)throw new UIKitSyntaxError('badString',line,column);
      let value;try{value=JSON.parse(match[0])}catch{throw new UIKitSyntaxError('badString',line,column)}
      out.push({...pos,type:'str',value});consume(match[0]);continue;
    }
    const num=/^-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?/.exec(rest);
    if(num){const value=Number(num[0]);if(!Number.isFinite(value))throw new UIKitSyntaxError('badNumber',line,column);out.push({...pos,type:'num',value});consume(num[0]);continue}
    const id=/^[A-Za-z_][A-Za-z0-9_]*/.exec(rest);
    if(id){out.push({...pos,type:'id',value:id[0]});consume(id[0]);continue}
    const mark=rest.startsWith('::')?'::':'{}(),.=;@'.includes(ch)?ch:null;
    if(mark){out.push({...pos,type:'punct',value:mark});consume(mark);continue}
    throw new UIKitSyntaxError('badToken',line,column,ch);
  }
  out.push({type:'end',value:'<end>',line,column});return out;
}
const componentMethods=Object.freeze({TabItem:'tab',Segment:'segment',NavItem:'nav_item',MenuItem:'button_event',RadioButton:'radio',Text:'text',Button:'button',Input:'input',Rectangle:'rectangle',TextArea:'text_area',Image:'image',Counter:'counter',Toggle:'toggle',Slider:'slider',Spacer:'spacer',Divider:'divider',Checkbox:'checkbox',ProgressBar:'progress',Spinner:'spinner',ButtonEvent:'button_event',SliderEvent:'slider_event',FlexSpacer:'flex_spacer',StretchDivider:'stretch_divider'});
// Names from before the library moved to snake_case still work.
const current=name=>name.replace(/([HVZ])Stack/,'$1stack').replace(/([a-z0-9])([A-Z])/g,'$1_$2').toLowerCase();
const alignmentNames=['start','center','end','stretch','topLeading','top','topTrailing','leading','trailing','bottomLeading','bottom','bottomTrailing'];
const alignmentIndex=name=>alignmentNames.findIndex(n=>current(n)===current(name));
const colorNames={black:0,white:16777215,red:16711680,green:65280,blue:255,gray:8421504,cyan:65535,orange:16753920,purple:8388736,yellow:16776960,pink:16738740};
const layoutTypes=['HStack','VStack','ZStack','Menu','Grid','GridView','ListView','Scroll','TabBar','NavBar','SegmentedControl'];
class Parser{
  constructor(text){this.tokens=lex(text);this.i=0}
  get t(){return this.tokens[this.i]}
  error(code,detail='',where=this.t){throw new UIKitSyntaxError(code,where.line,where.column,detail)}
  take(value){const type=/^[A-Za-z_][A-Za-z0-9_]*$/.test(value)?'id':'punct';if(this.t.type===type&&this.t.value===value){this.i++;return true}return false}
  expect(value){if(!this.take(value))this.error('expected',value)}
  identifier(){const t=this.t;if(t.type!=='id')this.error('expected','identifier');this.i++;return t.value}
  literal(){const t=this.t;if(t.type==='str'||t.type==='num'){this.i++;return t.value}if(t.type==='id'&&['true','false'].includes(t.value)){this.i++;return t.value==='true'}
    if(!this.helper&&t.type==='id'&&['Color','Align'].includes(t.value)&&this.imports?.has(t.value)){
      this.i++;this.expect('::');const method=this.identifier();this.helper=true;const args=this.args();this.helper=false;
      if(t.value==='Align'&&alignmentIndex(method)>=0&&args.length===0)return alignmentIndex(method);
      if(t.value==='Color'){
        if(own(colorNames,method)&&args.length===0)return colorNames[method];
        if(method==='rgb'&&args.length===3&&args.every(n=>Number.isSafeInteger(n)&&n>=0&&n<=255))return args[0]*65536+args[1]*256+args[2];
      }
      this.error('badValue',t.value+'::'+method,t);
    }
    this.error('literalOnly')}
  args(){const args=[];this.expect('(');if(!this.take(')')){do{args.push(this.literal());if(args.length>6)this.error('argumentCount')}while(this.take(','));this.expect(')')}return args}
  parse(){
    this.expect('import');this.expect('{');const imports=new Set();do{const name=this.identifier();if(imports.has(name)||!(name==='Window'||name==='Widget'||name==='Layout'||name==='Color'||name==='Align'||layoutTypes.includes(name)||own(componentMethods,name)))this.error('unsupportedWidget',name);imports.add(name)}while(this.take(','));this.expect('}');if(!imports.has('Window'))this.error('expected','Window import');this.imports=imports;this.expect('from');this.expect('@');this.expect('uikit');this.take(';');
    this.expect('func');this.expect('main');this.expect('(');this.expect(')');this.expect('{');this.take('mut');
    const receiver=this.identifier();this.expect('=');this.expect('Window');this.expect('::');this.expect('new');
    const window=this.args();this.take(';');const calls=[];
    while(!this.take('}')){
      const at=this.t;
      if(this.identifier()!==receiver)this.error('receiverOnly',receiver,at);
      this.expect('.');let name=current(this.identifier()),args;
      if(name==='widget'){
        this.expect('(');const type=this.identifier();if(!imports.has(type)||!own(componentMethods,type))this.error('unsupportedWidget',type);this.expect('::');const method=this.identifier();args=this.args();this.expect(')');
        if(method==='new')name=componentMethods[type];
        else if(type==='Text'&&method==='bold')name='bold_text';
        else if(type==='Text'&&method==='centered')name='centered_text';
        else if(type==='Rectangle'&&method==='rounded')name='rounded_rectangle';
        else this.error('unsupportedMethod',type+'::'+method);
      }else if(name==='layout'||name==='begin'){
        this.expect('(');const type=this.identifier();if(!imports.has(type)||!layoutTypes.includes(type))this.error('unsupportedWidget',type);this.expect('::');const method=this.identifier();if(method!=='new'&&!(method==='fill'&&name==='layout'&&type!=='ZStack'))this.error('unsupportedMethod',type+'::'+method);args=this.args();this.expect(')');args=[type,...args];name=name==='layout'?'typedRoot':'typedContainer';
      }else args=this.args();
      this.take(';');calls.push({name,args,at});
      if(calls.length>MAX_ENTRIES*2)this.error('entryLimit');
    }
    if(this.t.type!=='end')this.error('expected','end of source');return {window,calls};
  }
}
function countArgs(args,n,fail){if(args.length!==n)fail('argumentCount',String(n))}
function int(n,min,max,fail,name){if(!Number.isSafeInteger(n)||n<min||n>max)fail('badNumber',name);return n}
function str(s,max,fail,name){if(typeof s!=='string'||bytes(s)>max||/[\u0000-\u001f\u007f\ud800-\udfff]/u.test(s)||s.includes('${'))fail('badString',name);return s}
function bool(v,fail,name){if(typeof v!=='boolean')fail('badValue',name);return v}
function color(value,fail){if(Number.isSafeInteger(value)&&value>=0&&value<=0xffffff)return '#'+value.toString(16).padStart(6,'0');if(typeof value==='string'&&/^#[\da-f]{6}(?:[\da-f]{2})?$/i.test(value))return value;fail('badValue','color')}
const quote=s=>JSON.stringify(s).replaceAll('$','\\x24');
function object(s,fail){
  if(typeof s!=='string'||bytes(s)>4096)fail('badJSON');
  let value;try{value=JSON.parse(s)}catch{fail('badJSON')}
  if(!value||typeof value!=='object'||Array.isArray(value)||Object.keys(value).length>16)fail('badJSON');
  return value;
}
function keys(o,keys,fail){for(const k of Object.keys(o))if(!keys.includes(k))fail('unsupportedProperty',k)}
function enumValue(v,opts,fail,name){if(!opts.includes(v))fail('badValue',name);return v}
const cross=['center','top','bottom','stretch','start','end','leading','trailing'];
const layer=['center','top','bottom','left','right','topLeft','topRight','bottomLeft','bottomRight','topLeading','topTrailing','bottomLeading','bottomTrailing','leading','trailing','topCenter','bottomCenter','centerLeft','centerRight'];
const propsString=o=>Object.entries(o).map(([k,v])=>k+': '+v).join(', ');
function element(kind, label, props={}){return kind+'('+[label===undefined?'':quote(label),propsString(props)].filter(Boolean).join(', ')+')'}
function group(kind,props,body){return kind+'('+propsString(props)+') {\n'+body.join('\n')+'\n}'}
export function compileUIKit(input){
  const parser=new Parser(input),{window,calls}=parser.parse();
  const first=(c,d)=>{throw new UIKitSyntaxError(c,2,1,d)};
  countArgs(window,3,first);
  const title=str(window[0],128,first,'title');
  if(!title.trim())first('badString','title');
  const width=int(window[1],320,900,first,'width'),height=int(window[2],200,720,first,'height');
  let background='#1e293b', entryCount=0, signalCount=0, ended=false, closed=false;
  const declarations=[],events=[],ids=new Set(),radios=new Map(),spinnerColors=[];
  const root={kind:'VStack',props:{width:'Window.width',height:'Window.height',alignment:'stretch',padding:16,spacing:12},body:[]};
  const stack=[root];
  const addSignal=initial=>{const name='ui_preview_'+signalCount++;declarations.push('mut '+name+' = signal('+(typeof initial==='string'?quote(initial):initial)+')');return name}
  const failFor=call=>(code,detail='')=>parser.error(code,detail,call.at);
  const checkEntry=fail=>{if(++entryCount>MAX_ENTRIES)fail('entryLimit')};
  function event(id,signal,kind,initial,fail){
    int(id,1,2147483647,fail,'eventId');if(ids.has(id))fail('duplicateEvent',String(id));
    ids.add(id);events.push({id,signal,kind,initial});
  }
  function appendLeaf(kind,label,p,fail){
    checkEntry(fail);
    const parent=stack.at(-1);
    // The WASM native-form renderer requires automatic widths in a stretch
    // column. Preserve explicit UIKit widths by using a real aligned HStack.
    if(parent.kind==='VStack'&&own(p,'width')){
      if(stack.length>=MAX_DEPTH)fail('depthLimit');
      checkEntry(fail);parent.body.push(group('HStack',{alignment:'center',spacing:0},[element(kind,label,p)]));return;
    }
    if(parent.kind!=='VStack'&&!own(p,'width')&&!['Spacer','Divider'].includes(kind))fail('rowWidth',kind);
    parent.body.push(element(kind,label,p));
  }
  function appendGroup(kind,p,fail){
    const parent=stack.at(-1);
    if(parent.kind!=='VStack')fail('nestedGroup',kind);
    if(stack.length>=MAX_DEPTH)fail('depthLimit');
    checkEntry(fail);stack.push({kind,props:p,body:[]});
  }
  function layoutProps(kind,o,isRoot,fail){
    keys(o,['alignment','spacing','gap','padding','width','height','orientation'],fail);
    if(own(o,'spacing')&&own(o,'gap'))fail('badValue','spacing/gap');
    if(own(o,'orientation')&&o.orientation!==(kind==='HStack'?'horizontal':'vertical'))fail('badValue','orientation');
    const p={};
    p.alignment=enumValue(o.alignment??(kind==='VStack'?'stretch':'center'),kind==='VStack'?['stretch']:kind==='HStack'?cross:layer,fail,'alignment');
    p.spacing=int(o.spacing??o.gap??8,0,64,fail,'spacing');
    p.padding=int(o.padding??0,0,48,fail,'padding');
    if(isRoot){
      if(kind!=='VStack')fail('unsupportedRoot',kind);
      if(own(o,'width')&&o.width!=='Window.width')fail('badValue','width');
      if(own(o,'height')&&o.height!=='Window.height')fail('badValue','height');
      p.width='Window.width';p.height='Window.height';
    }else if(kind==='ZStack'){
      if(own(o,'width')||!own(o,'height'))fail('layerHeight');
      // This preflight accepts height/padding/alignment, not spacing.
      if(own(o,'spacing')||own(o,'gap'))fail('unsupportedProperty','spacing');
      delete p.spacing;p.height=int(o.height,20,300,fail,'height');
    }else if(own(o,'width')||own(o,'height'))fail('unsupportedProperty','nested stack dimensions');
    return p;
  }
  function typedStack(kind,args,fail){
    countArgs(args,1,fail);appendGroup(kind,layoutProps(kind,object(args[0],fail),false,fail),fail);
  }
  function button(label,w,h,id,fail){
    const p={width:int(w,24,width-32,fail,'width'),height:int(h,32,160,fail,'height')};
    if(id!==undefined){const sig=addSignal(0);event(id,sig,'button',0,fail);p.onClick='{ '+sig+' += 1 }'}
    appendLeaf('Button',str(label,256,fail,'label'),p,fail);
  }
  function widget(kind,label,json,fail){
    str(kind,32,fail,'kind');str(label,512,fail,'label');
    const allowed={
      Text:['width','height','size','color','align','hAlign','textAlign','weight','wrap'],
      Button:['width','height','size','enabled','eventId'],
      Rectangle:['width','height','background','radius','borderColor','borderWidth'],
      ProgressBar:['width','height','value','max'],
      Spinner:['radius'],
      Spacer:['minLength'],
      Divider:['thickness','color']
    };
    if(!own(allowed,kind))fail('unsupportedWidget',kind);
    const o=object(json,fail);keys(o,allowed[kind],fail);const p={};
    for(const [key,value] of Object.entries(o)){
      if(key==='eventId')continue;
      if(key==='width'){p.width=int(value,1,width-32,fail,key);continue}
      if(key==='height'){p.height=int(value,kind==='Button'?32:1,height-16,fail,key);continue}
      if(key==='color'||key==='background'||key==='borderColor'){p[key]=color(value,fail);continue}
      if(['align','hAlign','textAlign'].includes(key)){
        if(['align','hAlign','textAlign'].filter(k=>own(o,k)).length!==1)fail('badValue','text alignment');
        p.align=enumValue(value,['left','center','right','start','end'],fail,key);continue;
      }
      if(key==='weight'){p.weight=enumValue(value,['normal','bold'],fail,key);continue}
      if(key==='wrap'){p.wrap=enumValue(value,['word','none'],fail,key);continue}
      if(key==='enabled'){p.enabled=bool(value,fail,key);continue}
      let max=256,min=0;if(key==='size'){min=8;max=64}else if(key==='max'){min=1;max=1000000}else if(key==='value'){max=1000000}
      p[key]=int(value,min,max,fail,key);
    }
    if(kind==='Button'){
      if(!own(p,'height'))p.height=40;
      if(own(o,'eventId')){const sig=addSignal(0);event(o.eventId,sig,'button',0,fail);p.onClick='{ '+sig+' += 1 }'}
    }
    if(kind==='Rectangle'){p.height??=48;p.background??='#47617f'}
    if(kind==='ProgressBar'){p.max??=100;p.value??=0;p.height??=12;if(p.value>p.max||p.height<4)fail('badValue','progress')}
    if(kind==='Text'&&p.wrap==='word'&&!own(p,'height'))fail('badValue','wrapped Text requires height');
    if(!['Text','Button'].includes(kind)&&label!=='')fail('badValue','label');
    appendLeaf(kind,['Text','Button'].includes(kind)?label:undefined,p,fail);
  }
  for(const call of calls){
    const a=call.args,fail=failFor(call);
    if(closed)fail('afterShow');
    if(ended&&!['wait','close'].includes(call.name))fail('afterShow');
    const expectedItem={TabBar:'tab',SegmentedControl:'segment',NavBar:'nav_item'}[stack.at(-1).kind];
    if(expectedItem && ![expectedItem,'end','end_container','end_stack'].includes(call.name))fail('badValue',expectedItem);
    switch(call.name){
      case 'background':countArgs(a,1,fail);background=color(a[0],fail);break;
      case 'typedRoot':case 'typedContainer':{
        if(call.name==='typedRoot' && a[0]!=='VStack')fail('unsupportedRoot',a[0]);
        const [type,b,c,d,e]=a;
        if(type==='Menu'){
          countArgs(a,3,fail);
          appendGroup('VStack',layoutProps('VStack',{spacing:b,padding:c},false,fail),fail);
          break;
        }
        const columnWidth=width-2*root.props.padding;
        if(['TabBar','SegmentedControl','NavBar'].includes(type)){
          countArgs(a,type==='NavBar'?4:5,fail);
          if(b!==columnWidth)fail('badValue','bar width = window − 2 × padding');
          int(c,24,100,fail,'height');
          const index=int(d,0,15,fail,'selected'),sig=addSignal(index);
          if(type!=='NavBar')event(e,sig,'selection',index,fail);
          appendGroup(type,{selected:sig,height:c},fail);
          stack.at(-1).selection=index;
          break;
        }
        if(['Grid','ListView','GridView','Scroll'].includes(type)){
          countArgs(a,type==='GridView'?5:4,fail);
          let props;
          if(type==='Grid')props={width:columnWidth,columns:int(b,1,16,fail,'columns'),gap:int(c,0,48,fail,'gap'),cellHeight:int(d,12,300,fail,'cellHeight')};
          else if(type==='GridView')props={width:int(b*c+10*(b-1)+50,1,columnWidth,fail,'grid width'),columns:int(b,1,16,fail,'columns'),cellWidth:int(c,16,columnWidth,fail,'cellWidth'),cellHeight:int(d,12,300,fail,'cellHeight'),height:int(e,32,height,fail,'height')};
          else{
            props={width:int(b,25,columnWidth,fail,'width'),height:int(c,32,height,fail,'height')};
            if(type==='Scroll')Object.assign(props,{gap:int(d,0,48,fail,'gap'),scrollbar:true,dragScroll:false});
            else props.itemHeight=int(d,12,300,fail,'itemHeight');
          }
          appendGroup(type,props,fail);
          break;
        }
        countArgs(a,4,fail);let [kind,x,y,z]=a;
        const alignment=alignmentNames[kind==='ZStack'?y:z];
        if(!alignment||(kind==='ZStack'?[0,2,3].includes(y):z>3))fail('badValue','alignment');
        const p=kind==='ZStack'?{height:x,alignment,padding:z}:{spacing:x,padding:y,alignment};
        if(call.name==='typedRoot'){
          if(entryCount!==0||stack.length!==1)fail('rootFirst');
          if(kind!=='VStack')fail('unsupportedRoot',kind);
          root.props=layoutProps(kind,p,true,fail);
        }else appendGroup(kind,layoutProps(kind,p,false,fail),fail);
        break;
      }
      case 'root_layout':
        countArgs(a,2,fail);if(entryCount!==0||stack.length!==1)fail('rootFirst');
        if(!['Stack','VStack'].includes(a[0]))fail('unsupportedRoot',String(a[0]));
        root.props=layoutProps('VStack',object(a[1],fail),true,fail);break;
      case 'begin_hstack':typedStack('HStack',a,fail);break;
      case 'begin_vstack':typedStack('VStack',a,fail);break;
      case 'begin_zstack':typedStack('ZStack',a,fail);break;
      case 'begin_container':
        countArgs(a,2,fail);if(!['HStack','VStack','ZStack'].includes(a[0]))fail('unsupportedWidget',String(a[0]));
        typedStack(a[0],a.slice(1),fail);break;
      case 'begin_stack':
      case 'begin_stack_aligned':{
        countArgs(a,call.name==='begin_stack'?3:4,fail);
        const kind=bool(a[0],fail,'horizontal')?'HStack':'VStack';
        const p={spacing:a[1],padding:a[2],alignment:a[3]??(kind==='VStack'?'stretch':'center')};
        appendGroup(kind,layoutProps(kind,p,false,fail),fail);break;
      }
      case 'end':case 'end_container':case 'end_stack':{
        countArgs(a,0,fail);if(stack.length===1)fail('unbalanced');
        const done=stack.pop();if(!done.body.length)fail('emptyGroup');
        if(expectedItem && (done.selection>=done.body.length || done.body.length>16))fail('badValue','selection');
        stack.at(-1).body.push(group(done.kind,done.props,done.body));break;
      }
      case 'widget_json':countArgs(a,3,fail);widget(a[0],a[1],a[2],fail);break;
      case 'centered_text':
        countArgs(a,5,fail);appendLeaf('Text',str(a[0],512,fail,'text'),{size:int(a[1],8,64,fail,'size'),color:color(a[2],fail),width:int(a[3],1,width-32,fail,'width'),height:int(a[4],1,height-16,fail,'height'),align:'center'},fail);break;
      case 'rounded_rectangle':
        countArgs(a,4,fail);appendLeaf('Rectangle',undefined,{width:int(a[0],1,width-32,fail,'width'),height:int(a[1],1,height-16,fail,'height'),background:color(a[2],fail),radius:int(a[3],0,128,fail,'radius')},fail);break;
      case 'bold_text':countArgs(a,3,fail);appendLeaf('Text',str(a[0],512,fail,'text'),{size:int(a[1],8,64,fail,'size'),color:color(a[2],fail),weight:'bold'},fail);break;
      case 'text':
        countArgs(a,3,fail);appendLeaf('Text',str(a[0],512,fail,'text'),{size:int(a[1],8,64,fail,'size'),color:color(a[2],fail)},fail);break;
      case 'button':countArgs(a,3,fail);button(a[0],a[1],a[2],undefined,fail);break;
      case 'button_event':countArgs(a,4,fail);button(...a,fail);break;
      case 'input':case 'text_area':{
        countArgs(a,3,fail);const label=str(a[0],512,fail,'text'),isInput=call.name==='input',sig=addSignal(isInput?'':label);
        const p={value:sig,onChange:'{ |v| '+sig+' = v }',width:int(a[1],32,width-32,fail,'width'),height:int(a[2],isInput?36:48,240,fail,'height')};
        if(isInput)p.placeholder=quote(label);
        appendLeaf(isInput?'TextField':'TextArea',undefined,p,fail);break;
      }
      case 'tab':case 'segment':case 'nav_item':{
        countArgs(a,1,fail);
        const tag={tab:'TabItem',segment:'Segment',nav_item:'NavItem'}[call.name];
        if(!expectedItem||expectedItem!==call.name)fail('badValue',tag);
        checkEntry(fail);
        stack.at(-1).body.push(element(tag,str(a[0],80,fail,'label')));
        break;
      }
      case 'radio':{
        countArgs(a,3,fail);
        const groupId=int(a[1],1,256,fail,'group'),selected=bool(a[2],fail,'selected');
        if(!radios.has(groupId))radios.set(groupId,{signal:addSignal(0),count:0,selected:false});
        const radio=radios.get(groupId),index=++radio.count;
        if(selected){
          if(radio.selected)fail('badValue','one selected radio per group');
          radio.selected=true;
          const declaration=declarations.findIndex(line=>line.startsWith('mut '+radio.signal+' ='));
          declarations[declaration]='mut '+radio.signal+' = signal('+index+')';
        }
        appendLeaf('RadioButton',str(a[0],128,fail,'label'),{group:quote('group_'+groupId),selected:radio.signal+' == '+index,onClick:'{ '+radio.signal+' = '+index+' }'},fail);
        break;
      }
      case 'image':{
        countArgs(a,3,fail);
        if(a[0]!=='mikasa-bird.png')fail('badValue','mikasa-bird.png');
        appendLeaf('Image',a[0],{width:int(a[1],1,width-32,fail,'width'),height:int(a[2],1,height-16,fail,'height')},fail);
        break;
      }
      case 'checkbox':
        countArgs(a,2,fail);appendLeaf('Checkbox',str(a[0],256,fail,'label'),{value:addSignal(bool(a[1],fail,'checked')?1:0)},fail);break;
      case 'toggle':case 'counter':{
        countArgs(a,2,fail);if(stack.at(-1).kind!=='VStack')fail('nestedGroup',call.name);
        if(stack.length>=MAX_DEPTH)fail('depthLimit');
        const label=str(a[0],256,fail,'label'),isCounter=call.name==='counter';
        const sig=addSignal(isCounter?int(a[1],-1000000,1000000,fail,'initial'):(bool(a[1],fail,'checked')?1:0));
        const row=[element('Text',label,{width:96})];
        if(isCounter){
          row.push(element('Spacer',undefined,{minLength:4}),element('Button','−',{width:36,height:36,onClick:'{ '+sig+' -= 1 }'}),'Text("${'+sig+'}", width: 56, align: center)',element('Button','+',{width:36,height:36,onClick:'{ '+sig+' += 1 }'}));
        }else row.push(element('Switch',undefined,{value:sig,width:56,height:32}));
        for(let i=0;i<=row.length;i++)checkEntry(fail);
        stack.at(-1).body.push(group('HStack',{alignment:'center',spacing:6},row));break;
      }
      case 'slider':case 'slider_event':{
        countArgs(a,call.name==='slider'?3:4,fail);const min=int(a[0],-1000000,1000000,fail,'min'),max=int(a[1],min+1,1000000,fail,'max'),initial=int(a[2],min,max,fail,'value'),sig=addSignal(initial);
        if(call.name==='slider_event')event(a[3],sig,'slider',initial,fail);
        appendLeaf('Slider',undefined,{min,max,bind:sig,height:36},fail);break;
      }
      case 'spinner':countArgs(a,2,fail);spinnerColors.push(color(a[1],fail));appendLeaf('Spinner',undefined,{radius:int(a[0],8,32,fail,'radius')},fail);break;
      case 'progress':
        countArgs(a,4,fail);appendLeaf('ProgressBar',undefined,{value:int(a[0],0,int(a[1],1,1000000,fail,'max'),fail,'value'),max:a[1],width:int(a[2],4,width-32,fail,'width'),height:int(a[3],4,96,fail,'height')},fail);break;
      case 'rectangle':
        countArgs(a,3,fail);appendLeaf('Rectangle',undefined,{width:int(a[0],1,width-32,fail,'width'),height:int(a[1],1,height-16,fail,'height'),background:color(a[2],fail),radius:8},fail);break;
      case 'spacer':
        countArgs(a,1,fail);
        // A fixed spacer maps to a real fixed-size Spacer on the flow axis.
        appendLeaf('Spacer',undefined,stack.at(-1).kind==='HStack'?{width:int(a[0],1,128,fail,'length')}:{height:int(a[0],1,128,fail,'length')},fail);break;
      case 'flex_spacer':
        countArgs(a,1,fail);appendLeaf('Spacer',undefined,{minLength:int(a[0],0,128,fail,'minLength')},fail);break;
      case 'divider':case 'stretch_divider':
        countArgs(a,call.name==='divider'?1:2,fail);appendLeaf('Divider',undefined,call.name==='divider'?{width:240,height:1,color:color(a[0],fail)}:{thickness:int(a[0],1,16,fail,'thickness'),color:color(a[1],fail)},fail);break;
      case 'show':countArgs(a,0,fail);if(stack.length!==1)fail('unbalanced');ended=true;break;
      case 'wait':countArgs(a,1,fail);if(!ended)fail('showFirst');int(a[0],0,120000,fail,'timeout');break;
      case 'close':countArgs(a,0,fail);closed=true;break;
      default:fail('unsupportedMethod',call.name)
    }
  }
  if(stack.length!==1)parser.error('unbalanced');
  for(const group of radios.values())if(!group.selected)parser.error('badValue','one selected radio per group');
  if(!root.body.length)parser.error('emptyGroup');
  const source='App() {\n title: '+quote(title)+'\n width: '+width+'\n height: '+height+'\n minWidth: '+width+'\n minHeight: '+height+'\n background: '+background+'\n entry: UIKitPreview\n}\n\nview UIKitPreview() {\n'+declarations.join('\n')+'\n'+group(root.kind,root.props,root.body)+'\n}\n';
  return {source,width,height,events,spinnerColors};
}
// These examples are actual straight-line programmatic UIKit syntax. Some
// native convenience controls are lowered to a native-form-compatible row.
export function examples(locale='en',theme='dark'){
  const pt=locale==='pt',light=theme==='light';
  const paper=light?'241,236,228':'18,18,21';
  const ink=light?'22,19,17':'246,246,247';
  const muted=light?'94,86,79':'172,174,184';
  const rule=light?'207,198,185':'52,52,60';
  const red=light?'157,21,38':'255,88,109';
  const heading=(name,title,height,width=420)=>`    app = Window::new("${name}", ${width}, ${height})
    app.background(Color::rgb(${paper}))
    app.layout(VStack::fill(12, 24, Align::stretch()))
    app.widget(Text::bold(
        "//  MIKASA", 12, Color::rgb(${red})))
    app.widget(Text::bold(
        "${title}", 26, Color::rgb(${ink})))`;
  const t=(en,br)=>pt?br:en;
  const sample=(id,name,height,uses,lines)=>({
    id,name,code:`import {
    Window, Text, Color, VStack, Align,
    ${uses}
} from @uikit

func main() {
${heading(name,name,height)}
${lines.map(line=>'    app.'+line).join('\n')}
    app.show()
    app.wait(60000)
    app.close()
}`
  });
  const widget=item=>'widget('+item+')';
  const action=(text,id,w=372)=>widget(`ButtonEvent::new("${text}", ${w}, 40, ${id})`);
  const choice=(id,name,type,child,bar,labels)=>sample(id,name,254,type+', '+child+', ButtonEvent',[
    'begin('+type+'::new('+bar+'))',
    ...labels.map(s=>widget(child+'::new("'+s+'")')),
    'end()',action(t('Apply','Aplicar'),28)
  ]);
  const cards=(id,name,type,settings,labels,width,height)=>sample(id,name,height,type+', ButtonEvent',[
    'begin('+type+'::new('+settings+'))',
    ...labels.map((s,i)=>action(s,100+i,width)), 'end()'
  ]);
  const pages=[t('Home','Início'),t('Search','Busca'),t('Profile','Perfil')];
  const projects=['Mikasa','Astra','Mocida','UIKit','Effect','CLI'];
  return [
    {id:'form',name:pt?'Formulário':'Form',code:`import {
    Window, Text, Input, Checkbox, SliderEvent,
    ProgressBar, ButtonEvent, Color, VStack, Align
} from @uikit

func main() {
${heading(pt?'Painel':'Dashboard',pt?'Preferências':'Preferences',414)}
    app.widget(Input::new("${pt?'Seu nome':'Your name'}", 372, 42))
    app.widget(Checkbox::new("${pt?'Notificações':'Notifications'}", true))
    app.widget(Text::new(
        "Volume", 14, Color::rgb(${muted})))
    app.widget(SliderEvent::new(0, 100, 65, 42))
    app.widget(Text::new(
        "${pt?'Perfil completo · 65%':'Profile completion · 65%'}",
        14, Color::rgb(${muted})))
    app.widget(ProgressBar::new(65, 100, 372, 8))
    app.widget(ButtonEvent::new("${pt?'Salvar':'Save'}", 372, 42, 7))
    app.show()
    app.wait(60000)
    app.close()
}`},
    {id:'counter',name:pt?'Contador e layout':'Counter and layout',code:`import {
    Window, Text, Counter, Button, ButtonEvent,
    VStack, HStack, Align, Color, FlexSpacer,
    StretchDivider
} from @uikit

func main() {
${heading(pt?'Contador':'Counter',pt?'Contador reativo':'Reactive counter',274)}
    app.widget(StretchDivider::new(
        1, Color::rgb(${rule})))
    app.widget(Counter::new("Total", 3))
    app.widget(StretchDivider::new(
        1, Color::rgb(${rule})))
    app.begin(HStack::new(8, 4, Align::center()))
    app.widget(Button::new("${pt?'Voltar':'Back'}", 100, 40))
    app.widget(FlexSpacer::new(12))
    app.widget(ButtonEvent::new("OK", 100, 40, 1))
    app.end()
    app.show()
    app.wait(60000)
    app.close()
}`},
    {id:'anchor',name:pt?'Camadas e alinhamento':'Layers and alignment',code:`import {
    Window, Text, Rectangle, ZStack, Align,
    Color, VStack
} from @uikit

func main() {
${heading(pt?'Camadas':'Layers','ZStack',338,456)}
    app.widget(Text::new(
        "${pt?'Alinhamento inferior direito':'Bottom trailing alignment'}",
        14, Color::rgb(${muted})))
    app.begin(ZStack::new(
        160, Align::bottom_trailing(), 12))
    app.widget(Rectangle::rounded(
        308, 136, Color::rgb(${rule}), 8))
    app.widget(Rectangle::rounded(
        234, 108, Color::rgb(144,27,49), 8))
    app.widget(Rectangle::rounded(
        160, 80, Color::rgb(213,29,59), 8))
    app.widget(Text::centered(
        "${pt?'Camada':'Layer'}", 18, Color::white(), 112, 38))
    app.end()
    app.show()
    app.wait(60000)
    app.close()
}`},
    sample('menu',t('Action menu','Menu de ações'),328,'Menu, MenuItem',[
      'begin(Menu::new(8, 0))',
      widget(`MenuItem::new("${t('New project','Novo projeto')}", 372, 42, 10)`),
      widget(`MenuItem::new("${t('Open file','Abrir arquivo')}", 372, 42, 11)`),
      widget(`MenuItem::new("${t('Settings','Configurações')}", 372, 42, 12)`),
      'end()'
    ]),
    choice('tabs',t('Tabs','Abas'),'TabBar','TabItem','372, 56, 0, 20',pages),
    choice('segments',t('Segments','Segmentos'),'SegmentedControl','Segment','372, 40, 1, 21',
      [t('Day','Dia'),t('Week','Semana'),t('Month','Mês')]),
    choice('nav',t('Navigation','Navegação'),'NavBar','NavItem','372, 56, 0',pages.slice(0,2)),
    sample('radio',t('Single choice','Opção única'),308,'RadioButton, ButtonEvent',[
      widget(`RadioButton::new("${t('Automatic','Automática')}", 1, true)`),
      widget(`RadioButton::new("${t('Light','Clara')}", 1, false)`),
      widget(`RadioButton::new("${t('Dark','Escura')}", 1, false)`),
      action(t('Confirm','Confirmar'),24)
    ]),
    sample('notes',t('Notes','Notas'),374,'Input, TextArea, ButtonEvent',[
      widget(`Input::new("${t('Title','Título')}", 372, 40)`),
      widget(`TextArea::new("${t('Write a note','Escreva uma nota')}", 372, 124)`),
      action(t('Save draft','Salvar rascunho'),31)
    ]),
    sample('audio',t('Sound controls','Controles de som'),358,'Toggle, Divider, Slider, Spacer, ButtonEvent',[
      widget(`Toggle::new("${t('Audio','Áudio')}", true)`),
      widget(`Divider::new(Color::rgb(${rule}))`),
      widget(`Text::new("Volume", 14, Color::rgb(${muted}))`),
      widget('Slider::new(0, 100, 45)'),widget('Spacer::new(8)'),
      action(t('Apply','Aplicar'),25)
    ]),
    sample('progress',t('Progress','Progresso'),290,'Spinner, ProgressBar, ButtonEvent',[
      widget(`Spinner::new(14, Color::rgb(${red}))`),
      widget(`Text::new("${t('Building','Compilando')} · 75%", 14, Color::rgb(${muted}))`),
      widget('ProgressBar::new(75, 100, 372, 10)'),action(t('Cancel','Cancelar'),26)
    ]),
    cards('grid',t('Button grid','Grade de botões'),'Grid','2, 8, 48',projects,164,320),
    cards('list',t('Project list','Lista de projetos'),'ListView','372, 156, 50',projects,324,300),
    cards('scroll',t('Scrolling','Rolagem'),'Scroll','372, 160, 10',projects,340,310),
    cards('tiles',t('Scrolling grid','Grade com rolagem'),'GridView','2, 156, 52, 128',projects,156,290),
    sample('image',t('Image','Imagem'),362,'Image, ButtonEvent',[
      widget('Image::new("mikasa-bird.png", 160, 160)'),action(t('Select','Selecionar'),27)
    ])
  ];
}
