// 写操作探测：只用第二个号 b。不离开、不修改第一个号现有的房间。任何拒绝都立即停止，不重试。
import { load, eapi } from './ncm.mjs';
import fs from 'node:fs';
const sleep = ms => new Promise(r => setTimeout(r, ms));
const hide = v => JSON.stringify(v, (k, x) => /token|accid|music_u|csrf|cookie/i.test(k) ? '<隐藏>' : x);
const acc = { a: load('a'), b: load('b') }, P = '/api/listen/together/multi/', log = [];
async function call(w, name, uri, data = {}) {
  await sleep(3000);
  const { body } = await eapi(uri, data, acc[w].cookies);
  log.push({ w, name, data, body: JSON.parse(hide(body)) }); fs.writeFileSync('probe-out/log2.json', JSON.stringify(log, null, 1));
  console.log(`[${w}] ${name} code=${body.code} ${hide(body).slice(0, 380)}`);
  return body;
}
const st = await call('a', 'a 的房间', P + 'match/status/get'), snapA = st.data?.multiLtRoomSnapshot;
const ownA = String(snapA?.multiRoomInfoDTO?.creatorId) === acc.a.uid, only = snapA?.multiLtRoomUserAgg?.onlineNums === 1;
console.log('a 是房主:', ownA, '仅 a 在线:', only);
const bs = await call('b', 'b 的房间', P + 'match/status/get');
if (bs.data?.multiLtRoomSnapshot) { console.log('b 已在房间中，停止'); process.exit(); }
const mk = await call('b', '建私密房，不带校验值', P + 'room/create', { type: 1, songId: '442682', groupIds: '[]', inviteUids: '[]' });
const room = mk.data?.success === true && mk.data.multiLtRoomSnapshot?.roomId;
if (room) {
  try {
    await call('b', '心跳', P + 'match/heartbeat', { roomId: room });
    await call('b', '推歌，不带校验值', P + 'match/song/operate', { roomId: room, songId: '442760', bizId: '0', operate: 1 });
    await call('b', '待播', P + 'match/wait/song/list', { roomId: room, page: '{"size":20,"cursor":""}' });
    await call('b', '成员', P + 'match/room/user/list', { roomId: room });
  } finally { await call('b', '退房', P + 'match/exit', { roomId: room, exitType: 'NORMAL_END' }); }
} else console.log('建房未成功，停止写操作');
await call('b', 'b 的最终状态', P + 'match/status/get');
