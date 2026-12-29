// 只在官方页面顶层运行：点页面自带按钮、读播放进度。不读取歌曲地址、登录信息，不改浏览器标识。
(() => {
  if (window.top !== window || !/(^|\.)music\.163\.com$/.test(location.hostname)) return;
  // 页面里不止一个声音元素：全部记下，只跟踪有总时长的那个（歌曲）
  const all = [];
  const song = () => all.filter(e => isFinite(e.duration) && e.duration > 5).at(-1) || null;
  const play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function () { const i = all.indexOf(this); if (i >= 0) all.splice(i, 1); all.push(this); return play.apply(this, arguments); };
  const say = (k, v) => window.ipc.postMessage(JSON.stringify({ k, t: Date.now(), ...v }));
  const $ = (s, d = document) => d.querySelector(s);
  const inner = () => { try { return $('#g_iframe').contentDocument; } catch { return null; } };
  const click = (n) => { if (n) n.click(); return !!n; };
  const mp = window.__mp = {
    list: () => all.map(e => ({ pos: +e.currentTime.toFixed(2), dur: String(e.duration), paused: e.paused, ended: e.ended, stream: !!e.srcObject, blob: e.currentSrc.startsWith('blob:'), vol: e.volume, muted: e.muted })),
    state: () => { const el = song(); return ({
      pos: el ? +el.currentTime.toFixed(3) : null, dur: el && isFinite(el.duration) ? +el.duration.toFixed(1) : null,
      paused: el ? el.paused : null, ready: el ? el.readyState : null, vol: el ? el.volume : null,
      err: el && el.error ? el.error.code : null, title: ($('.m-playbar .name') || {}).textContent || '',
      login: !!$('.m-tophead .head img'), hash: location.hash.slice(0, 40), tip: ($('.m-sysmsg, .zcnt .tip') || {}).textContent || '', bar: ($('.m-playbar .time') || {}).textContent || '', btn: ($('.m-playbar .ply') || { dataset: {} }).dataset.action || '',
    }); },
    go: (id) => { location.hash = '/song?id=' + id; return true; },
    start: (id) => { const d = inner(); return !!d && click($(`#content-operation a[data-res-action="play"][data-res-id="${id}"]`, d)); },
    toggle: () => click($('.m-playbar .ply')),
    pause: () => song() && !song().paused ? mp.toggle() : false,
    resume: () => song() && song().paused ? mp.toggle() : false,
    seek: (s) => { const el = song(); if (!el) return false; el.currentTime = s; return true; },
    volume: (v) => { if (!all.length) return false; all.forEach(e => { e.volume = v; }); return true; },
    // 连续采样：播放位置与系统时钟的差值变化
    drift: (ms) => { const el = song(); if (!el) return false; const a = []; const h = setInterval(() => el && a.push(el.currentTime * 1000 - Date.now()), 100);
      setTimeout(() => { clearInterval(h); const b = a[0]; const d = a.map(x => x - b); say('drift', { n: a.length, min: Math.round(Math.min(...d)), max: Math.round(Math.max(...d)), last: Math.round(d.at(-1)) }); }, ms); return true; },
    // 跳转后多久真正出现新进度，以及误差
    seekTime: (s) => { const el = song(); if (!el) return false; const t = performance.now(), e = el;
      e.addEventListener('seeked', () => { const ms = performance.now() - t; const p = e.currentTime; setTimeout(() => say('seeked', { ms: Math.round(ms), at: +p.toFixed(3), after500: +e.currentTime.toFixed(3) }), 500); }, { once: true });
      e.currentTime = s; return true; },
    run: (name, ...a) => { let r; try { r = mp[name](...a); } catch (e) { r = 'error ' + e.message; } say(name, { r }); },
  };
  addEventListener('DOMContentLoaded', () => say('loaded', {}));
})();
