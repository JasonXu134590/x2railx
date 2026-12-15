// SPDX-License-Identifier: GPL-3.0-only
// Browser verification harness for x2railx.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const http = require('node:http');
const { spawn } = require('node:child_process');
const root = process.env.X2RAILX_DIST ? path.resolve(process.env.X2RAILX_DIST) : path.resolve(__dirname, '../../dist');
const editorDist = process.argv.find(a=>a.startsWith('--editor-dist='))?.slice(14);
const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
const chrome = process.env.CHROME_PATH || (process.platform === 'win32' ? 'C:/Program Files/Google/Chrome/Application/chrome.exe' : '/usr/bin/chromium');
const requests=[];
const server=http.createServer((req,res)=>{
  requests.push({method:req.method,url:req.url});
  const url=new URL(req.url,'http://localhost'), editor=url.pathname.startsWith('/_editor/');
  const sdk=url.pathname.startsWith('/_sdk/');
  const base=sdk ? process.env.RAILABILITY_SDK && path.resolve(process.env.RAILABILITY_SDK) : editor ? editorDist && path.resolve(editorDist) : root;
  if(!base){res.writeHead(404).end();return;}
  const pathname=sdk ? url.pathname.slice(5) : editor ? url.pathname.slice(8) : url.pathname.replace(/^\/converter/,'');
  const file=path.resolve(base,'.'+(pathname==='/'?'/index.html':pathname));
  if(!file.startsWith(base+path.sep)){res.writeHead(403).end();return;}
  fs.readFile(file,(error,data)=>{if(error){res.writeHead(404).end();return;}res.setHeader('Content-Type',({'.wasm':'application/wasm','.js':'text/javascript','.css':'text/css','.html':'text/html','.svg':'image/svg+xml'})[path.extname(file)]||'application/octet-stream');res.end(data);});
});
let browser, socket;
const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'x2railx-browser-'));
(async () => {
  // Use high ports: Windows can allocate a low ephemeral port blocked by Chrome.
  for (;;) {
    try {
      await new Promise((resolve,reject) => {
        const failed = error => { server.off('listening',ready); reject(error); };
        const ready = () => { server.off('error',failed); resolve(); };
        server.once('error',failed);server.once('listening',ready);
        server.listen(49152 + Math.floor(Math.random()*16384),'127.0.0.1');
      });
      break;
    } catch (error) { if(error.code!=='EADDRINUSE') throw error; }
  }
  browser = spawn(chrome, ['--headless=new', '--disable-gpu', '--no-first-run',
    '--no-default-browser-check', '--remote-debugging-port=0', '--window-size=1440,1000',
    `--user-data-dir=${profile}`, 'about:blank'], { stdio: 'ignore' });
  let launchError;
  browser.on('error', error => { launchError = error; });
  const portFile = path.join(profile, 'DevToolsActivePort');
  for (let i = 0; !fs.existsSync(portFile) && i < 100; i++) {
    if (launchError) throw launchError;
    await pause(100);
  }
  const port = fs.readFileSync(portFile, 'utf8').split('\n')[0];
  const tabs = await new Promise((resolve,reject) => {
    const request=http.get(`http://127.0.0.1:${port}/json`, response => {
      let body='';response.setEncoding('utf8');response.on('data',part=>body+=part);
      response.on('error',reject);response.on('end',()=>{try{resolve(JSON.parse(body));}catch(error){reject(error);}});
    }).on('error',reject);
    request.setTimeout(15000,()=>request.destroy(new Error('Chrome debugging endpoint did not respond')));
  });
  socket = new WebSocket(tabs.find(tab => tab.type === 'page').webSocketDebuggerUrl);
  await new Promise((resolve,reject) => {
    const timer=setTimeout(()=>reject(new Error('Chrome debugging connection timed out')),15000);
    socket.addEventListener('open',()=>{clearTimeout(timer);resolve();},{once:true});
    socket.addEventListener('error',()=>{clearTimeout(timer);reject(new Error('Chrome debugging connection failed'));},{once:true});
  });
  let seq = 0;
  let api2DialogAccept = !process.argv.includes('--toolbox');
  const pending = new Map(), errors = [];
  socket.addEventListener('message', event => {
    const msg = JSON.parse(event.data);
    if (msg.method === 'Page.javascriptDialogOpening' && true) send('Page.handleJavaScriptDialog',{accept:api2DialogAccept}).catch(()=>{});
    if (msg.method === 'Runtime.exceptionThrown') errors.push(msg.params.exceptionDetails);
    if (pending.has(msg.id)) {
      const { resolve, reject, timer } = pending.get(msg.id);
      clearTimeout(timer); pending.delete(msg.id);
      msg.error ? reject(new Error(JSON.stringify(msg.error))) : resolve(msg.result);
    }
  });
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const id = ++seq;
    const timer = setTimeout(() => { pending.delete(id); reject(new Error(`Timeout: ${method}`)); }, ['--complex','--toolbox-routes','--route-performance','--panels'].some(f=>process.argv.includes(f)) ? 120000 : 15000);
    pending.set(id, { resolve, reject, timer });
    socket.send(JSON.stringify({ id, method, params }));
  });
  const evaluate = async expression => {
    const result = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails));
    return result.result.value;
  };
  const frame = () => evaluate('new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))');
  const click = async selector => { await evaluate(`(() => { const e = document.querySelector(${JSON.stringify(selector)}); if (!e) throw new Error('Missing ' + ${JSON.stringify(selector)} + ' Actions: ' + [...document.querySelectorAll('[data-action]')].map(e=>e.dataset.action)); e.click(); })()`); await frame(); };
  const enableDeveloper = async () => {
    if (!await evaluate('document.querySelector("#developerMode").checked')) {
      await click('#aboutButton');await click('#developerMode');await click('#closeAbout');
    }
  };
  const key = async (key, modifiers = 0) => {
    const windowsVirtualKeyCode = key.length === 1 ? key.toUpperCase().charCodeAt(0)
      : ({Backspace:8,Enter:13,Escape:27,ArrowLeft:37,ArrowUp:38,ArrowRight:39,ArrowDown:40})[key] || 0;
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key, modifiers, windowsVirtualKeyCode });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key, modifiers, windowsVirtualKeyCode });
    await frame();
  };
  const mouse = (type, x, y, buttons = 0) => send('Input.dispatchMouseEvent', {
    type, x, y, buttons, button: type === 'mouseMoved' && !buttons ? 'none' : 'left', clickCount: 1,
  });
  const selectNode = async index => {
    await click('#interactionModes [data-tool="select"]');
    await click('[data-category="nodes"]');
    await click(`#elementList [data-index="${index}"]`);
    await click('[data-action="locate"]');
  };
  const position = () => evaluate(`[...document.querySelectorAll('[data-field="position"]')].map(e => Number(e.value))`);
  await send('Runtime.enable');
  const baseURL=`http://127.0.0.1:${server.address().port}`;
  await require('./site.cjs')({assert,fs,path,root,baseURL,editorDist,requests,evaluate,click,frame,pause,send,mouse,enableDeveloper,errors});
})().catch(error=>{console.error(error);process.exitCode=1;}).finally(()=>{socket?.close();browser?.kill();server.close();console.log(`Browser profile: ${profile}`);});
