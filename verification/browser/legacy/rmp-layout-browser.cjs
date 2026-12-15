// Uses the user's local example, without adding it to the fixture collection.
module.exports=async({assert,evaluate,click,frame,pause,send,errors})=>{
 const fs=require('node:fs'),path=require('node:path');
 const input=process.argv.find(v=>v.startsWith('--rmp-file='))?.slice(11)||(process.argv.includes('--rmp-beijing')?'rmp_Beijing.json':'rmp_example.json');
 const beijing=input==='rmp_Beijing.json',shanghai=input==='rmp_example.json';
 const root=path.resolve(__dirname,'..'),name=path.basename(input,'.json').toLowerCase().replaceAll('_','-'),out=path.join(root,'target',shanghai?'rmp-layout':name);fs.mkdirSync(out,{recursive:true});
 const source=JSON.parse(fs.readFileSync(path.join(root,input),'utf8'));
 const representative=shanghai?'嘉定北':beijing?'西单':source.graph.nodes.find(n=>n.key.startsWith('stn_')&&!n.attributes[n.attributes.type]?.textVertical&&n.attributes[n.attributes.type]?.names?.[0]?.trim()&&!n.attributes[n.attributes.type]?.names?.[0]?.includes('\n'))?.attributes;
 const stationName=typeof representative==='string'?representative:representative[representative.type].names[0].trim();
 const load=async(value,name)=>{await evaluate(`(()=>{const dt=new DataTransfer();dt.items.add(new File([${JSON.stringify(JSON.stringify(value))}],${JSON.stringify(name)}));const e=document.querySelector('#fileInput');e.files=dt.files;e.dispatchEvent(new Event('change',{bubbles:true}));})()`);await pause(400);await frame();};
 await evaluate(`(()=>{HTMLAnchorElement.prototype.click=function(){window.rmpDownload=fetch(this.href).then(r=>r.blob());};const fill=CanvasRenderingContext2D.prototype.fillText;window.rmpPaint=[];CanvasRenderingContext2D.prototype.fillText=function(text,x,y,...rest){rmpPaint.push({text,font:this.font,align:this.textAlign,x,y});return fill.call(this,text,x,y,...rest);};})()`);
 const exportPng=async name=>{
  await evaluate(`window.rmpDownload=null;window.rmpPaint=[];document.querySelector('#exportAutoScale').checked=false;document.querySelector('#exportScale').value='1';`);
  await click('#exportPngButton');for(let i=0;i<200&&!await evaluate('!!window.rmpDownload');i++)await pause(50);
  const images=await evaluate(`rmpDownload.then(async b=>{const bitmap=await createImageBitmap(b);const c=document.createElement('canvas');c.width=Math.min(1100,bitmap.width);c.height=Math.min(900,bitmap.height);c.getContext('2d').drawImage(bitmap,0,0);const full=await new Promise(r=>{const f=new FileReader();f.onload=()=>r(f.result);f.readAsDataURL(b);});const crop=c.toDataURL();c.width=bitmap.width;c.height=Math.min(650,bitmap.height);c.getContext('2d').drawImage(bitmap,0,-Math.max(0,bitmap.height-650));return {full,crop,legend:c.toDataURL(),width:bitmap.width,height:bitmap.height};})`);
  for(const key of ['full','crop','legend'])fs.writeFileSync(path.join(out,`${name}-${key}.png`),Buffer.from(images[key].split(',')[1],'base64'));
  return evaluate('window.rmpPaint');
 };
 const before=path.join(root,'target',shanghai?'rmp-import-before.json':`${name}-before.json`);
 if(fs.existsSync(before)){await load(JSON.parse(fs.readFileSync(before,'utf8')),'before.json');await exportPng('before');}
 await load(source,input);
 const paint=await exportPng('after');
 let west;
 if(beijing){
  west=paint.find(p=>p.text==='西单');assert.ok(west);assert.ok(west.font.includes('9px'));assert.equal(west.align,'left');
  assert.ok(paint.some(p=>p.text==='S1线'&&p.font.includes('7px')));
  assert.ok(paint.some(p=>p.text==='Line 11'));
 }else if(shanghai){
 for(const [name,x,y] of [['线路号',-80,2672],['Number of Metro Lines',-80,2687],['市域线',90,2672],['纪翟路站-国家会展中心站',1170,2727],['From the Jidi Road Station to the National Exhibition and Convention Center Station',1170,2742]]){
  const label=paint.find(p=>p.text===name);assert.ok(label,name);assert.equal(label.align,'left');assert.ok(Math.abs(label.x-x)<0.01,`${name} x=${label.x}`);assert.ok(Math.abs(label.y-y)<0.01,`${name} y=${label.y}`);
 }
 const masks=paint.filter(p=>p.text==='███████');assert.ok(masks.some(a=>masks.some(b=>Math.abs(b.y-a.y-15)<0.01)), 'source mask row spacing');
 west=paint.find(p=>p.text==='嘉定北');const east=paint.find(p=>p.text==='南翔');
 assert.ok(west);assert.equal(west.align,'right');assert.ok(west.font.includes('12.67px'));
 const english=paint.find(p=>p.text==='North Jiading');assert.ok(english);assert.ok(english.font.includes('6.67px'));
 assert.ok(east);
 }
 if(!shanghai&&!beijing){west=paint.find(p=>p.text===stationName);assert.ok(west,stationName);assert.ok(paint.some(p=>/[\u4e00-\u9fff]/.test(p.text)));}
 // Real canvas draw uses the same offsets and sizes as exported PNG.
 await evaluate('window.rmpPaint=[]');await click('#fitButton');await frame();
 const screen=await evaluate(`rmpPaint.find(p=>p.text===${JSON.stringify(stationName)})`);assert.ok(screen);assert.equal(screen.align,west.align);assert.equal(screen.font,west.font);
 await evaluate('window.rmpDownload=null');await click('#exportRailxButton');for(let i=0;i<200&&!await evaluate('!!window.rmpDownload');i++)await pause(50);
 const saved=await evaluate(`rmpDownload.then(b=>new Promise(r=>{const f=new FileReader();f.onload=()=>r(f.result);f.readAsDataURL(b);}))`);fs.writeFileSync(path.join(out,'optimized.railx'),Buffer.from(saved.split(',')[1],'base64'));
 await evaluate(`rmpDownload.then(b=>{const dt=new DataTransfer();dt.items.add(new File([b],'optimized.railx'));const e=document.querySelector('#fileInput');e.files=dt.files;e.dispatchEvent(new Event('change',{bubbles:true}));})`);await pause(400);await frame();
 const reopened=await exportPng('reopened');assert.deepEqual(reopened.find(p=>p.text===stationName),west);
 await send('Emulation.setDeviceMetricsOverride',{width:320,height:740,deviceScaleFactor:1,mobile:true});await send('Emulation.setTouchEmulationEnabled',{enabled:true});await frame();
 assert.equal(await evaluate('document.documentElement.scrollWidth<=innerWidth'),true);
 fs.writeFileSync(path.join(out,'mobile.png'),Buffer.from((await send('Page.captureScreenshot',{format:'png'})).data,'base64'));
 assert.deepEqual(errors,[]);console.log(`RMP layout passed: ${input}, Canvas/PNG font and anchor agreement, RAILX reopen, 320px layout. Artifacts: ${out}`);
};
