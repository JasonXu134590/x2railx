// SPDX-License-Identifier: GPL-3.0-only
const $ = id => document.getElementById(id);
const officialEditor = 'https://editor.railab.cc';
const params = new URLSearchParams(location.search);
const framed = window.parent !== window;
function allowedEditorOrigin(value) {
  try {
    const { origin, protocol, hostname } = new URL(value);
    if (origin !== value) return;
    if (protocol === 'https:' && hostname.endsWith('.railab.cc') ||
        (protocol === 'http:' || protocol === 'https:') && ['localhost', '127.0.0.1'].includes(hostname)) return origin;
  } catch { /* Invalid origin. */ }
}
const editorOrigin = allowedEditorOrigin(params.get('editorOrigin') ?? officialEditor);
const embedded = framed && params.get('embed') === 'editor' && !!editorOrigin;
document.documentElement.classList.toggle('embedded', embedded);
let worker, generation = 0, downloadUrl, selectedFile, result, editorRequest;

$('openLicenses').addEventListener('click', () => $('licenseDialog').showModal());
$('closeLicenses').addEventListener('click', () => $('licenseDialog').close());
for (const section of document.querySelectorAll('[data-notice]')) {
  section.addEventListener('toggle', async () => {
    if (!section.open || section.dataset.state) return;
    section.dataset.state = 'loading';
    const content = section.querySelector('pre');
    content.textContent = '正在加载…';
    try {
      const response = await fetch(new URL(section.dataset.notice, import.meta.url));
      if (!response.ok) throw new Error('Notice unavailable');
      content.textContent = await response.text();
      section.dataset.state = 'loaded';
    } catch {
      delete section.dataset.state;
      content.textContent = '无法加载。请收起后重新展开。';
    }
  });
}

function isCslMap(file, bytes) {
  if (/\.cslmap(?:\.gz)?$/i.test(file.name) || (bytes[0] === 0x1f && bytes[1] === 0x8b)) return true;
  let start = bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf ? 3 : 0;
  while ([9, 10, 11, 12, 13, 32].includes(bytes[start])) start++;
  return bytes[start] === 60;
}

async function sendResult(target, origin, selected) {
  try {
    const bytes = await selected.blob.arrayBuffer();
    if (selected !== result) return;
    target.postMessage({type: 'x2railx:result:v1', name: selected.name, bytes}, origin, [bytes]);
  } catch {
    showEditorError();
  }
}
function showEditorError() {
  $('error').textContent = '无法连接编辑器。请重试，或下载 RAILX 后打开。';
  $('error').hidden = false;
}
function finishEditorRequest() {
  clearTimeout(editorRequest?.timer);
  editorRequest = undefined;
  $('openInEditor').disabled = false;
}
$('openInEditor').addEventListener('click', () => {
  if (!result || editorRequest) return;
  $('error').hidden = true;
  if (embedded) {
    void sendResult(window.parent, editorOrigin, result);
    return;
  }
  const origin = editorOrigin ?? officialEditor;
  const target = window.open(origin + '/#x2railx', '_blank');
  if (!target) { showEditorError(); return; }
  $('openInEditor').disabled = true;
  editorRequest = {
    target, origin, result,
    timer: setTimeout(() => { finishEditorRequest(); showEditorError(); }, 30_000),
  };
});
window.addEventListener('message', ({source, origin, data}) => {
  if (embedded && source === window.parent && origin === editorOrigin) {
    if (data?.type === 'x2railx:init:v1') source.postMessage({type: 'x2railx:ready:v1'}, origin);
    if (data?.type === 'x2railx:convert:v1' && data.file instanceof File) void convert(data.file);
  }
  const request = editorRequest;
  if (request && source === request.target && origin === request.origin && data?.type === 'x2railx:ready:v1') {
    finishEditorRequest();
    void sendResult(request.target, request.origin, request.result);
  }
});
let stopStyleVM;
function runStyleVM(request, target) {
  $('statusText').textContent = '正在转换车站样式…';
  let vm, timer;
  const stop = () => {
    clearTimeout(timer);
    vm?.terminate();
    stopStyleVM = undefined;
  };
  const finish = response => {
    if (stopStyleVM !== stop || worker !== target) return;
    stop();
    target.postMessage(response);
  };
  stopStyleVM = stop;
  try {
    const url = new URL('./pkg/__BUILD_VERSION__/aarcs-vm.js', import.meta.url);
    vm = new Worker(url, {type:'module'});
    timer = setTimeout(() => finish({warning:'车站样式转换超过 45 秒'}), 45000);
    vm.onmessage = e => finish(e.data);
    vm.onmessageerror = () => finish({warning:'无法读取车站样式结果'});
    vm.onerror = e => {
      e.preventDefault();
      finish({warning:'车站样式模块加载失败，请检查 ' + url.pathname + ' 是否可访问'});
    };
    vm.postMessage(request);
  } catch (error) {
    finish({warning:'无法启动车站样式模块（' + error.name + '）'});
  }
}
function reset() {
  stopStyleVM?.();
  generation++; worker?.terminate(); worker = undefined;
  finishEditorRequest();
  if (downloadUrl) URL.revokeObjectURL(downloadUrl);
  downloadUrl = undefined;
  result = undefined;
  $('openInEditor').hidden = $('conversionSpinner').hidden = true;
  $('download').hidden = $('cancel').hidden = $('error').hidden = $('notes').hidden = true;
  $('download').removeAttribute('href'); $('noteList').replaceChildren(); $('notes').open = false;
}
function fail(message) {
  stopStyleVM?.();
  worker?.terminate(); worker = undefined; $('cancel').hidden = true;
  $('conversionSpinner').hidden = true;
  $('statusText').textContent = '未生成文件'; $('error').textContent = message; $('error').hidden = false;
}
async function convert(file) {
  if (selectedFile !== file) $('cslSettings').hidden = true;
  selectedFile = file;
  reset(); const current = generation;
  const mode = $('transitMode').value, simplifyPaths = $('simplifyPaths').checked;
  $('fileName').textContent = file.name; $('fileName').hidden = false;
  if (file.size > 128 * 1024 * 1024) { fail('文件超过 128 MiB，请选择较小的文件。'); return; }
  $('conversionSpinner').hidden = false;
  $('statusText').textContent = '正在读取文件…'; $('cancel').hidden = false;
  try {
    const buffer = await file.arrayBuffer(); if (current !== generation) return;
    $('cslSettings').hidden = !isCslMap(file, new Uint8Array(buffer));
    $('statusText').textContent = '正在转换…';
    worker = new Worker(new URL('./worker.js?v=__BUILD_VERSION__', import.meta.url), {type:'module'});
    worker.onerror = () => { if (current === generation) fail('转换程序加载失败，请刷新页面重试。'); };
    worker.onmessage = ({data}) => {
      if (current !== generation) return;
      if (data.styleRequest) { runStyleVM(data.styleRequest, worker); return; }
      if (data.error) { fail(data.error); return; }
      const blob = new Blob([data.bytes], {type:'application/octet-stream'});
      downloadUrl = URL.createObjectURL(blob);
      $('download').href = downloadUrl;
      const stem = file.name.replace(/\.(?:(?:aarc\.|rmp\.)?json|txt|cslmap(?:\.gz)?|gz)$/i, '')
        .replace(/[\\/\u0000-\u001f]/g, '_').slice(0, 250).trim();
      $('download').download = (stem || 'converted') + '.railx';
      $('download').hidden = false; $('cancel').hidden = true;
      result = {blob, name: $('download').download};
      $('openInEditor').hidden = framed && !embedded;
      $('conversionSpinner').hidden = true;
      $('statusText').textContent = '转换完成。';
      if (data.metrics) {
        const {units, probes, skipped, sourceControls, vectorBindings} = data.metrics;
        const li = document.createElement('li');
        li.textContent = '样式转换处理了 ' + units + ' 个绘制单元，执行 ' + probes + ' 次参数和几何探测，' + skipped + ' 个单元沿用基础外观。' +
          sourceControls + ' 个绑定保留脚本参数，' + vectorBindings + ' 个绑定包含矢量路径。';
        $('noteList').append(li);
      }
      for (const note of data.notes) { const li = document.createElement('li'); li.textContent = note; $('noteList').append(li); }
      $('noteCount').textContent = `（${$('noteList').childElementCount}）`; $('notes').hidden = !$('noteList').childElementCount;
      worker.terminate(); worker = undefined;
    };
    worker.postMessage({buffer, name:file.name, mode, simplifyPaths}, [buffer]);
  } catch (error) { if (current === generation) fail('无法读取文件：' + error.message); }
}
$('fileInput').addEventListener('change', event => {
  const file = event.target.files[0]; event.target.value = ''; if (file) convert(file);
});
function clearSelection() {
  reset();
  selectedFile = undefined;
  $('cslSettings').hidden = $('fileName').hidden = true;
}
$('cancel').addEventListener('click', () => { clearSelection(); $('statusText').textContent = '已取消，可重新选择文件'; });
for (const type of ['dragover','drop']) document.addEventListener(type, event => event.preventDefault());
$('dropZone').addEventListener('dragover', () => $('dropZone').classList.add('dragover'));
$('dropZone').addEventListener('dragleave', () => $('dropZone').classList.remove('dragover'));
$('dropZone').addEventListener('drop', event => {
  $('dropZone').classList.remove('dragover');
  if (event.dataTransfer.files.length !== 1) { clearSelection(); fail('请一次选择一个地图文件。'); return; }
  convert(event.dataTransfer.files[0]);
});
window.addEventListener('pagehide', event => { if (!event.persisted) reset(); });

for (const id of ['transitMode', 'simplifyPaths']) $(id).addEventListener('change', () => { if (selectedFile && !$('cslSettings').hidden) convert(selectedFile); });
