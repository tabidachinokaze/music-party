// 只读接口取样：为界面和播放确认字段。每次间隔 1.5 秒。
import { load, eapi } from './ncm.mjs'; import fs from 'node:fs';
const a = load('a'), out = {}, only = v => JSON.parse(JSON.stringify(v, (k, x) => /token|accid/i.test(k) ? '<隐藏>' : x));
const jobs = {
  daily: ['/api/v3/discovery/recommend/songs', {}], playlists: ['/api/user/playlist', { uid: a.uid, limit: 30, offset: 0, includeVideo: true }],
  likes: ['/api/song/like/get', { uid: a.uid }], personalized: ['/api/personalized/playlist', { limit: 12, total: true, n: 1000 }],
  hot: ['/api/search/hotkeyword/list/get', {}], toplist: ['/api/toplist', {}], suggest: ['/api/cloudsearch/pc', { s: '久石譲', type: 100, limit: 3, offset: 0 }],
  url: ['/api/song/enhance/player/url/v1', { ids: '[442682]', level: 'exhigh', encodeType: 'flac' }],
  lyric: ['/api/song/lyric/v1', { id: 1971144922, cp: false, tv: 0, lv: 0, rv: 0, kv: 0, yv: 0, ytv: 0, yrv: 0 }],
  detail: ['/api/v3/song/detail', { c: '[{"id":442682},{"id":1971144922}]' }], comments: ['/api/v1/resource/comments/R_SO_4_442682', { rid: '442682', limit: 5, offset: 0 }],
  conversations: ['/api/msg/private/users', { offset: 0, limit: 5, total: 'true' }],
};
for (const [k, [u, d]] of Object.entries(jobs)) { await new Promise(r => setTimeout(r, 1500)); try { const { body } = await eapi(u, d, a.cookies); out[k] = only(body); console.log(k, body.code, Object.keys(body).join(',').slice(0, 120)); } catch (e) { console.log(k, 'ERR', e.message); } }
fs.mkdirSync('probe-out', { recursive: true }); fs.writeFileSync('probe-out/read.json', JSON.stringify(out));
