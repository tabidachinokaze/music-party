// 扫码登录页，只监听本机。用法：node server.mjs
import http from 'node:http';
import { createRequire } from 'node:module';
import path from 'node:path';
import { eapi, newDevice, save, load, whoami } from './ncm.mjs';
const require = createRequire(import.meta.url);
const base = path.join(path.dirname(process.execPath), 'node_modules/npm/node_modules/qrcode-terminal/vendor/QRCode');
const QR = require(base), LEVEL = require(path.join(base, 'QRErrorCorrectLevel.js'));

const PORT = 8765, NAMES = { a: '第一个号', b: '第二个号' };
const st = { slot: null, phase: 'loading', svg: '', note: '', done: {} };
const sleep = ms => new Promise(r => setTimeout(r, ms));

function svg(text) {
  const q = new QR(-1, LEVEL.M); q.addData(text); q.make();
  const n = q.getModuleCount(); let d = '';
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) if (q.isDark(y, x)) d += `M${x + 4} ${y + 4}h1v1h-1z`;
  return `<svg viewBox="0 0 ${n + 8} ${n + 8}" shape-rendering="crispEdges" role="img" aria-label="登录二维码"><rect width="100%" height="100%" fill="#fff"/><path d="${d}"/></svg>`;
}

async function login(slot) {
  st.slot = slot; let note = '';
  for (;;) {
    const cookies = newDevice();
    st.phase = 'loading'; st.svg = '';
    const k = await eapi('/api/login/qrcode/unikey', { type: 3 }, cookies);
    if (!k.body.unikey) throw new Error('没有拿到二维码，业务码 ' + k.body.code);
    Object.assign(cookies, k.set);
    st.svg = svg('https://music.163.com/login?codekey=' + k.body.unikey); st.phase = 'wait'; st.note = note; note = '';
    for (;;) {
      await sleep(2500);
      let r; try { r = await eapi('/api/login/qrcode/client/login', { key: k.body.unikey, type: 3 }, cookies); } catch { continue; }
      const c = r.body.code;
      if (c === 801) st.phase = 'wait';
      else if (c === 802) st.phase = 'scanned';
      else if (c === 800) break; // 过期，换新码
      else if (c === 803) {
        Object.assign(cookies, r.set);
        if (!cookies.MUSIC_U) throw new Error('授权成功，但没有收到登录凭据');
        const me = await whoami(cookies);
        if (!me) throw new Error('授权成功，但查不到账号身份');
        if (Object.values(st.done).some(d => d.uid === me.uid)) { note = `“${me.nickname}”已经登录过了，请换另一个号扫`; break; }
        save(slot, { uid: me.uid, nickname: me.nickname, savedAt: new Date().toISOString(), cookies });
        st.done[slot] = me; console.log('saved', slot); return;
      } else throw new Error(`登录被拒绝，业务码 ${c}${r.body.message ? '：' + r.body.message : ''}`); // 风控等情况：停下，不重试
    }
  }
}

const page = `<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>扫码登录网易云</title>
<style>body{margin:0;min-height:100vh;display:grid;place-items:center;background:#DCE8EC;color:#17303B;font:16px/1.6 'Microsoft YaHei','Noto Sans SC',sans-serif;text-align:center}main{width:min(340px,90vw)}h1{font-size:24px;margin:0 0 4px}p{margin:0 0 18px;color:#354B55}#q{aspect-ratio:1;border-radius:24px;overflow:hidden;background:#fff;display:grid;place-items:center}#q svg{width:100%;display:block}#s{font-weight:700;margin:16px 0 6px;min-height:26px}#n{color:#8A3A1E;min-height:26px}ul{list-style:none;padding:0;margin:10px 0 0;text-align:left}li{padding:4px 0}</style>
<main><h1 id="t">扫码登录</h1><p>打开手机网易云音乐，用"扫一扫"扫码并确认</p><div id="q"></div><div id="s" role="status"></div><div id="n"></div><ul id="d"></ul></main>
<script>const $=i=>document.getElementById(i),T={loading:'正在取二维码…',wait:'等待扫码',scanned:'已扫码，请在手机上点确认',finished:'两个号都已保存，可以关闭这个页面',error:'已停止'};let last;
async function f(){try{const s=await(await fetch('state')).json();$('t').textContent=s.phase=='finished'?'登录完成':s.name+'：扫码登录';if(last!==s.svg){last=s.svg;$('q').innerHTML=s.svg}$('q').hidden=!s.svg;$('s').textContent=T[s.phase];$('n').textContent=s.note;$('d').replaceChildren(...s.done.map(x=>{const l=document.createElement('li');l.textContent='✓ '+x.slot+'：'+x.nickname;return l}))}catch{$('s').textContent='登录工具已关闭'}setTimeout(f,1000)}f()</script></html>`;

http.createServer((q, r) => {
  if (!/^(127\.0\.0\.1|localhost):\d+$/.test(q.headers.host ?? '')) { r.writeHead(403).end(); return; }
  if (q.url === '/state') {
    r.writeHead(200, { 'content-type': 'application/json; charset=utf-8', 'cache-control': 'no-store' });
    r.end(JSON.stringify({ phase: st.phase, name: NAMES[st.slot] ?? '', svg: st.svg, note: st.note, done: Object.entries(st.done).map(([s, m]) => ({ slot: NAMES[s], nickname: m.nickname })) })); return;
  }
  r.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' }).end(page);
}).listen(PORT, '127.0.0.1', () => console.log('ready', PORT));

try {
  for (const slot of ['a', 'b']) {
    const old = load(slot), me = old && await whoami(old.cookies).catch(() => null);
    if (me) st.done[slot] = me; else await login(slot);
  }
  st.phase = 'finished'; st.svg = ''; st.note = ''; console.log('finished');
} catch (e) { st.phase = 'error'; st.svg = ''; st.note = e.message; console.log('error', e.message); }
