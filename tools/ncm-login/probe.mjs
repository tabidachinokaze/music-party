// 多人接口探测。只读查询在前；写操作仅限两个自有账号之间的私密房，任一步被拒即停止，不重试。
// 不携带、不伪造 checkToken：先确认服务端在缺少它时的真实反应。
import { load, eapi } from './ncm.mjs';
import fs from 'node:fs';
const sleep = ms => new Promise(r => setTimeout(r, ms));
const hide = v => JSON.stringify(v, (k, x) => /token|accid|music_u|csrf|cookie/i.test(k) ? '<隐藏>' : x);
const acc = { a: load('a'), b: load('b') };
fs.mkdirSync('probe-out', { recursive: true });
const log = [];
async function call(who, name, uri, data = {}) {
  await sleep(2500);
  const { body } = await eapi(uri, data, acc[who].cookies);
  log.push({ who, name, data, body: JSON.parse(hide(body)) });
  fs.writeFileSync('probe-out/log.json', JSON.stringify(log, null, 1));
  console.log(`[${who}] ${name} code=${body.code} ${hide(body).slice(0, 420)}`);
  return body;
}
const P = '/api/listen/together/multi/';
const mode = process.argv[2];
for (const w of ['a', 'b']) await call(w, '房间状态', P + 'match/status/get');
const s = await call('a', '搜歌', '/api/cloudsearch/pc', { s: '久石让', type: 1, limit: 10, offset: 0, total: true });
const free = (s.result?.songs ?? []).filter(x => (x.privilege?.fee ?? x.fee) !== 1 && (x.privilege?.st ?? 0) >= 0);
console.log('可用候选', free.map(x => x.id + ':' + x.name).join(', '));
if (mode === 'create' && free[0]) {
  const r = await call('a', '建私密房(不带校验值)', P + 'room/create', { type: 1, songId: String(free[0].id), groupIds: '[]', inviteUids: '[]' });
  console.log('建房结果', r.data?.success === true ? '成功' : '未成功');
  await call('a', '建房后状态', P + 'match/status/get');
}
