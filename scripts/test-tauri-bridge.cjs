const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');
const root = path.join(__dirname, '..');
const names = {"tauri.conf.json": "src-tauri/tauri.conf.json", "default.json": "src-tauri/capabilities/default.json", "renderer.js": "app/frontend/js/renderer.js", "navigation.js": "app/frontend/js/renderer/navigation.js"};
const source = name => fs.readFileSync(path.join(root, names[name]),'utf8');

(async () => {
  const calls = [];
  const handlers = {};
  const windowCalls = [];
  const selection = {
    ready() {},
    on(event, selector, fn) { if (typeof selector === 'string') handlers[selector] = fn; },
    addClass() { return this; },
    removeClass() { return this; },
    text() { return this; }
  };
  const ctx = vm.createContext({
    $: () => selection, document: { documentElement: {setAttribute() {}} },
    setTimeout() {}, console: {log() {}}, localStorage: {getItem() {return null;}},
    window: { matchMedia() {return {matches:false};}, __TAURI__: {
      core: { async invoke(command, args) {
        assert.equal(this, ctx.window.__TAURI__.core);
        calls.push([command,args]);
        if (command === 'list_dir') return ['one.pdf','two.pdf'];
        if (command === 'convert') return {outputPaths:['out.pdf']};
      } },
      window: {getCurrentWindow() {
        return {async minimize() {windowCalls.push('minimize');}, async close() {windowCalls.push('close');}};
      }}
    }}
  });
  const conf = JSON.parse(source('tauri.conf.json'));
  const cap = JSON.parse(source('default.json'));
  assert.equal(conf.app.withGlobalTauri, true);
  assert.deepEqual(cap.windows, ['main']);
  assert.ok(!cap.remote);
  assert.deepEqual(cap.permissions.sort(), ['core:default','core:window:allow-close','core:window:allow-minimize']);
  vm.runInContext(source('renderer.js'),ctx);
  vm.runInContext(source('navigation.js'),ctx);
  vm.runInContext('options.conversionType = "pdf2txt"',ctx);
  await vm.runInContext('convertFolder("example folder")',ctx);
  assert.deepEqual(JSON.parse(JSON.stringify(calls)), [
    ['list_dir',{dirPath:'example folder'}],
    ['convert',{req:{inputPath:'one.pdf', conversionType:'pdf2txt',inputFile:null}}],
    ['convert',{req:{inputPath:'two.pdf', conversionType:'pdf2txt',inputFile:null}}],
  ]);
  await handlers['#navButtonMinimize']();
  await handlers['#navButtonExit']();
  assert.deepEqual(windowCalls,['minimize','close']);
  ctx.window.__TAURI__ = undefined;
  await assert.rejects(() => vm.runInContext('invoke("convert")', ctx), /Tauri v2 invoke API not available/);
  console.log('Tauri v2 bridge contract mock passed: app config, folder IPC, scoped window permissions and missing bridge');
})().catch(err => {console.error(err); process.exitCode = 1;});
