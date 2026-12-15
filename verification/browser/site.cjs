// SPDX-License-Identifier: GPL-3.0-only
module.exports=async({assert,fs,path,root,baseURL,editorDist,requests,evaluate,click,frame,pause,send,mouse,enableDeveloper,errors})=>{
  const out=path.resolve(root,'../target/browser');fs.mkdirSync(out,{recursive:true});
  const ready=async expression=>{for(let i=0;i<150;i++){if(await evaluate(expression))return;await pause(100);}throw Error('Timeout: '+expression+' '+await evaluate('document.body.innerText'));};
  const source={version:78,graph:{nodes:[{key:'a',attributes:{x:200,y:200,type:'jr-east-basic','jr-east-basic':{names:['中央站','Central'],textVertical:true,nameOffsetY:'top',lines:[-1,0,1]}}},{key:'b',attributes:{x:500,y:200,type:'shmetro-basic','shmetro-basic':{names:['终点站','Terminal']}}}],edges:[{key:'line',source:'a',target:'b',attributes:{type:'simple',style:'single-color','single-color':{color:['test','1','#2255aa','#ffffff']}}}]}};
  const load=async (value,name='test.json')=>{await evaluate(`(()=>{const d=new DataTransfer();d.items.add(new File([${JSON.stringify(typeof value==='string'?value:JSON.stringify(value))}],${JSON.stringify(name)},{type:'application/json'}));const e=document.querySelector('#fileInput');e.files=d.files;e.dispatchEvent(new Event('change',{bubbles:true}));})()`);};
  await send('Page.navigate',{url:baseURL+'/converter/'});await ready('document.readyState === "complete" && !!document.querySelector("#fileInput")');
  assert.equal(await evaluate('document.querySelector("header .github-link").href'), 'https://github.com/JasonXu134590/x2railx');
  assert.ok(await evaluate('document.querySelector("#cslSettings").hidden'));
  await click('#openLicenses');
  await ready('document.querySelector("#licenseDialog").open');
  await click('[data-notice="LICENSE"] summary');
  await ready('document.querySelector("[data-notice=LICENSE] pre").textContent.includes("GNU GENERAL PUBLIC LICENSE")');
  assert.ok(await evaluate(`(() => {
    const panel = document.querySelector('.license-body');
    const close = document.querySelector('.license-close');
    const top = close.getBoundingClientRect().top;
    panel.scrollTop = panel.scrollHeight;
    return panel.scrollTop > 0 && close.getBoundingClientRect().top === top
      && getComputedStyle(panel).scrollbarWidth === 'thin';
  })()`));
  await click('#licenseDialog button');
  await ready('!document.querySelector("#licenseDialog").open');
  assert.ok(await evaluate('document.querySelector("#openInEditor").hidden'));
  await load(source);await ready('!document.querySelector("#download").hidden');
  assert.equal(await evaluate('document.querySelector("#download").download'),'test.railx');
  assert.ok(await evaluate('document.querySelector("#cslSettings").hidden'));
  const bytes=await evaluate('fetch(document.querySelector("#download").href).then(r=>r.arrayBuffer()).then(b=>Array.from(new Uint8Array(b)))');
  assert.equal(Buffer.from(bytes).subarray(0,8).toString('hex'),'5241494c58040000');fs.writeFileSync(path.join(out,'converted.railx'),Buffer.from(bytes));
  await click('#notes summary');assert.ok(await evaluate('document.querySelectorAll("#noteList li").length>0'));
  fs.writeFileSync(path.join(out,'desktop.png'),Buffer.from((await send('Page.captureScreenshot',{format:'png'})).data,'base64'));
  const aarc = {
    schema:'aarc.project',
    points:[{id:1,pos:[100,100],sta:1},{id:2,pos:[300,100],sta:1}],
    lines:[{id:10,pts:[1,2]}],
    staStyles:[{id:'custom',code:'throw new Error("External style executed")'}],
    config:{staStyleChain:['custom']}
  };
  await load(JSON.stringify(JSON.stringify(aarc)), 'sample.aarc.json');
  await ready('!document.querySelector("#download").hidden');
  assert.equal(await evaluate('document.querySelector("#download").download'), 'sample.railx');
  const aarcBytes=await evaluate('fetch(document.querySelector("#download").href).then(r=>r.arrayBuffer()).then(b=>Array.from(new Uint8Array(b)))');
  assert.match(await evaluate('document.querySelector("#noteList").textContent'), /自定义车站脚本/);
  assert.ok(await evaluate('document.querySelector("#cslSettings").hidden'));
  // The server serves JavaScript MIME only for .js. Check that the VM is
  // lazy and that conversion succeeds, not just that a file was produced.
  assert.ok(!requests.some(r=>r.url.endsWith('/aarcs-vm.js')));
  await load({...aarc, config:{staStyleChain:['res:11']}, staStyles:[{
    id:11, name:'Circle', code:"register('staStyle',{params:[{name:'r',type:'number',default:6,min:1,max:10}],drawPoint(p,c,f,o){c.beginPath();c.arc(...p.pos,o.r,0,7);c.fill()}})"
  }]}, 'styled.aarc.json');
  await ready('!document.querySelector("#download").hidden');
  assert.ok(requests.some(r=>r.url.endsWith('/aarcs-vm.js')));
  assert.match(await evaluate('document.querySelector("#noteList").textContent'), /2 个车站.*1 份原生样式/);
  assert.match(await evaluate('document.querySelector("#noteList").textContent'), /2 个绘制单元/);
  if(process.env.RAILABILITY_SDK) await require('./aarcs-visual.cjs')({assert,evaluate});
  // Exercise CSL options through the real browser worker, including gzip input.
  const csl = '<CSLExportXML><Nodes>' + [[1,0,0],[2,1000,0],[3,500,1000],[4,4,0],[5,1004,0],[6,504,1000]].map(([id,x,z])=>`<Node id="${id}"><Pos x="${x}" z="${z}"/></Node>`).join('')  + '</Nodes><Segments>' + ['Train','Metro'].flatMap(type=>[[[0,0],[500,-200],[1000,0],10,11],[[1000,0],[750,500],[500,1000],11,12],[[500,1000],[250,500],[0,0],12,10]].map(([a,b,c,sn,en])=>`<Seg sn="${sn}" en="${en}" icls="${type} Track"><Points>${[a,b,c].map(([x,z])=>`<P x="${x}" z="${z}"/>`).join('')}</Points></Seg>`)).join('') + '</Segments><Transports>' + [['Train',[1,2,3]],['Train',[4,6,5]],['Metro',[1,2]]].map(([type,ids],i)=>`<Trans name="Line ${i}" type="${type}"><Stops>${ids.map(id=>`<Stop node="${id}"/>`).join('')}</Stops></Trans>`).join('') + '</Transports></CSLExportXML>';
  const packed = [...require('node:zlib').gzipSync(csl)];
  await evaluate(`(()=>{const d=new DataTransfer();d.items.add(new File([new Uint8Array(${JSON.stringify(packed)})],'city.cslmap.gz'));const e=document.querySelector('#fileInput');e.files=d.files;e.dispatchEvent(new Event('change',{bubbles:true}));})()`);
  await ready('!document.querySelector("#download").hidden');
  assert.equal(await evaluate('document.querySelector("#download").download'),'city.railx');
  assert.ok(await evaluate('!document.querySelector("#cslSettings").hidden'));
  assert.ok(await evaluate('document.querySelector("#noteList").textContent.includes("2 条线路") && document.querySelector("#noteList").textContent.includes("地理约束示意图")'));
  assert.equal(await evaluate('document.querySelector("#mergeLoops")===null'),true);
  await click('#simplifyPaths');await ready('!document.querySelector("#download").hidden');
  assert.ok(await evaluate('document.querySelector("#noteList").textContent.includes("2 条线路") && document.querySelector("#noteList").textContent.includes("未简化路径")'));
  await click('#simplifyPaths');await ready('!document.querySelector("#download").hidden');
  assert.ok(await evaluate('document.querySelector("#noteList").textContent.includes("圆角曲线")'));
  await evaluate('(()=>{const e=document.querySelector("#transitMode");e.value="train";e.dispatchEvent(new Event("change"));})()');
  await ready('!document.querySelector("#download").hidden');
  assert.ok(await evaluate('document.querySelector("#noteList").textContent.includes("1 条线路")'));
  await evaluate('(()=>{const e=document.querySelector("#transitMode");e.value="metro";e.dispatchEvent(new Event("change"));})()');
  await ready('!document.querySelector("#download").hidden');
  assert.ok(await evaluate('document.querySelector("#noteList").textContent.includes("1 条线路") && !document.querySelector("#noteList").textContent.includes("自动合并")'));
  await load('bad JSON');await ready('!document.querySelector("#error").hidden');assert.ok(await evaluate('document.querySelector("#cslSettings").hidden'));assert.equal(await evaluate('document.querySelector("#download").hidden'),true);
  await load(source);await click('#cancel');await pause(300);assert.equal(await evaluate('document.querySelector("#download").hidden'),true);assert.ok(await evaluate('document.querySelector("#status").textContent.includes("取消")'));
  await load(source);await load('bad JSON');await ready('!document.querySelector("#error").hidden');await pause(250);assert.equal(await evaluate('document.querySelector("#download").hidden'),true,'old worker cannot publish stale success');
  await send('Emulation.setDeviceMetricsOverride',{width:320,height:740,deviceScaleFactor:1,mobile:true});
  await load(source);await ready('!document.querySelector("#download").hidden');
  await evaluate('document.querySelector("#download").addEventListener("click",e=>{e.preventDefault();window.tappedDownload=e.currentTarget.href;});document.querySelector("#download").scrollIntoView({block:"center"})');await frame();
  const point=await evaluate('(()=>{const e=document.querySelector("#download"),r=e.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2,h:r.height,hit:e.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2))}})()');assert.ok(point.h>=44&&point.hit);
  await send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[{x:point.x,y:point.y}]});await send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]});await ready('!!window.tappedDownload');
  assert.equal(await evaluate('document.documentElement.scrollWidth<=innerWidth'),true);
  fs.writeFileSync(path.join(out,'mobile.png'),Buffer.from((await send('Page.captureScreenshot',{format:'png'})).data,'base64'));
  assert.ok(requests.every(r=>r.method==='GET'),'no file upload requests');
  assert.ok(await evaluate('performance.getEntriesByType("resource").every(r=>new URL(r.name).origin===location.origin||r.name.startsWith("blob:"))'),'no external runtime');
  if(editorDist){
    await send('Page.addScriptToEvaluateOnNewDocument',{source:"localStorage.setItem('railx.tutorialSeen','1');localStorage.setItem('railx.language','zh-CN');"});
    await send('Emulation.setDeviceMetricsOverride',{width:1440,height:1000,deviceScaleFactor:1,mobile:false});
    await send('Page.navigate',{url:baseURL+'/_editor/editor.html'});await ready('!!document.querySelector(".element-row")');
    await evaluate(`(()=>{const d=new DataTransfer();d.items.add(new File([new Uint8Array(${JSON.stringify(aarcBytes)})],'sample.railx'));const e=document.querySelector('#fileInput');e.files=d.files;e.dispatchEvent(new Event('change',{bubbles:true}));})()`);
    await ready('document.querySelector("#documentName").value === "sample.aarc.json"');
    const rejected = await evaluate(`(async()=>{
      const api=await import('./pkg/railability.js');
      try { await api.open_project(new TextEncoder().encode(${JSON.stringify(JSON.stringify(aarc))}), 'raw.aarc.json'); }
      catch { return document.querySelector('#documentName').value === 'sample.aarc.json'; }
      return false;
    })()`);
    assert.ok(rejected, 'Editor rejects raw AARC and preserves the converted document');
    await evaluate(`(()=>{const d=new DataTransfer();d.items.add(new File([new Uint8Array(${JSON.stringify(bytes)})],'converted.railx'));const e=document.querySelector('#fileInput');e.files=d.files;e.dispatchEvent(new Event('change',{bubbles:true}));})()`);await pause(300);await frame();
    await click('[data-category=stations]');await click('#elementList [data-index="0"]');await click('[data-inspector-tab=appearance]');
    await evaluate(`(()=>{
      const input=document.querySelector('[data-native-path="/labelLayout/main/weight"]');
      const sections=[];
      for(let parent=input?.parentElement;parent;parent=parent.parentElement)
        if(parent.tagName==='DETAILS' && !parent.open) sections.unshift(parent);
      for(const section of sections) section.querySelector(':scope > summary')?.click();
    })()`);
    assert.ok(await evaluate('document.querySelector("[data-native-path=\\"/labelLayout/main/weight\\"]").checkVisibility()'));
    await evaluate('(()=>{const e=document.querySelector("[data-native-path=\\"/labelLayout/main/weight\\"]");e.value="800";e.dispatchEvent(new Event("change",{bubbles:true}));})()');await frame();
    await enableDeveloper();const raw=()=>evaluate('JSON.parse(document.querySelector("#rawEditor").value)');assert.equal((await raw()).labelLayout.main.weight,'800');
    await click('#undoButton');assert.equal((await raw()).labelLayout.main.weight,'400');await click('#redoButton');assert.equal((await raw()).labelLayout.main.weight,'800');
    await evaluate('HTMLAnchorElement.prototype.click=function(){window.savedFile=fetch(this.href).then(r=>r.blob())}');await click('#exportPngButton');await ready('!!window.savedFile');assert.equal(await evaluate('savedFile.then(b=>b.type)'),'image/png');
    await evaluate('window.savedFile=null');await click('#exportRailxButton');await ready('!!window.savedFile');await evaluate('savedFile.then(b=>{const d=new DataTransfer();d.items.add(new File([b],"reopen.railx"));const e=document.querySelector("#fileInput");e.files=d.files;e.dispatchEvent(new Event("change",{bubbles:true}));})');await pause(300);await click('[data-category=stations]');await click('#elementList [data-index="0"]');assert.equal((await raw()).labelLayout.main.weight,'800');
    const before=await raw();await load(source);await pause(300);assert.deepEqual(await raw(),before,'editor refuses original external graph without replacing document');
  }
  const cslExample=process.argv.find(a=>a.startsWith('--csl-example='))?.slice('--csl-example='.length);
  if(editorDist && cslExample) {
    const project=JSON.parse(fs.readFileSync(cslExample.replace(/\.railx$/,'.json'),'utf8'));
    const data=[...fs.readFileSync(cslExample)];
    await evaluate(`(()=>{const d=new DataTransfer();d.items.add(new File([new Uint8Array(${JSON.stringify(data)})],'csl.railx'));const e=document.querySelector('#fileInput');e.files=d.files;e.dispatchEvent(new Event('change',{bubbles:true}));})()`);
    await click('[data-category=stations]');
    await ready(`document.querySelectorAll('#elementList .element-row').length===${project.nodes.filter(n=>n.station).length}`);
    await click('#fitButton');await frame();
    fs.writeFileSync(path.join(out,'csl-editor.png'),Buffer.from((await send('Page.captureScreenshot',{format:'png'})).data,'base64'));
    await evaluate('window.savedFile=null');await click('#exportRailxButton');await ready('!!window.savedFile');
    const reopened=await evaluate('savedFile.then(b=>b.arrayBuffer()).then(b=>Array.from(new Uint8Array(b)))');
    await evaluate('window.savedFile=null');await click('#exportPngButton');await ready('!!window.savedFile');
    const preview=await evaluate('savedFile.then(b=>b.arrayBuffer()).then(b=>Array.from(new Uint8Array(b)))');
    fs.writeFileSync(path.join(out,'csl-export.png'),Buffer.from(preview));
    assert.equal(Buffer.from(reopened).subarray(0,8).toString('hex'),'5241494c58040000');
    console.log('CSL example opened and saved in editor: '+project.paths.length+' paths, '+project.nodes.filter(n=>n.station).length+' stations.');
  }
  assert.deepEqual(errors,[]);console.log('Website passed: local conversion, binary download, error/retry/cancel/race, GitHub links, subdirectory hosting and 320px touch'+(editorDist?', editor file boundary, font edit, undo/redo, PNG and RAILX reopen.':'.'));
};
