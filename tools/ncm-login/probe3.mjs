// 写操作探测：只用第二个号 b。不离开、不修改第一个号现有的房间。任何拒绝都立即停止，不重试。
import { load, eapi } from './ncm.mjs';
import fs from 'node:fs';
const sleep = ms => new Promise(r => setTimeout(r, ms));
const hide = v => JSON.stringify(v, (k, x) => /token|accid|music_u|csrf|cookie/i.test(k) ? '<隐藏>' : x);
const acc = { a: load('a'), b: load('b') }, P = '/api/listen/together/multi/', log = [];
async function call(w, name, uri, data = {}) {
  await sleep(2200);
  const { body } = await eapi(uri, data, acc[w].cookies);
  log.push({ w, name, data, body: JSON.parse(hide(body)) }); fs.writeFileSync('probe-out/log3.json', JSON.stringify(log, null, 1));
  console.log(`[${w}] ${name} code=${body.code} ${hide(body).slice(0, 380)}`);
  return body;
}
const st = await call('a', 'a 的房间', P + 'match/status/get'), snapA = st.data?.multiLtRoomSnapshot;
const ownA = String(snapA?.multiRoomInfoDTO?.creatorId) === acc.a.uid, only = snapA?.multiLtRoomUserAgg?.onlineNums === 1;
console.log('a 是房主:', ownA, '仅 a 在线:', only);
const bs = await call('b', 'b 的房间', P + 'match/status/get');
if (bs.data?.multiLtRoomSnapshot) { console.log('b 已在房间中，停止'); process.exit(); }
const ok = (n, v) => { console.log((v ? 'OK   ' : 'FAIL ') + n); return v; };
if (process.argv[2] === 'join') {
  if (!ownA || !only) { console.log('不满足条件，不加入'); process.exit(); }
  const id = snapA.roomId;
  await call('b', '预览', P + 'landing/info/get', { roomId: id, inviterUid: acc.a.uid });
  const j = await call('b', '加入，不带校验值', P + 'match/ack', { roomId: id, inviterUid: acc.a.uid, agree: true });
  if (ok('加入', j.data?.success === true && j.data.multiLtRoomSnapshot?.roomId === id)) {
    const m = await call('a', 'a 看到的房间', P + 'match/status/get');
    ok('a 看到两人在线', m.data?.multiLtRoomSnapshot?.multiLtRoomUserAgg?.onlineNums === 2);
    const x = await call('b', '退房', P + 'match/exit', { roomId: id, exitType: 'NORMAL_END' }); ok('退出', x.data?.success === true);
    const z = await call('a', 'a 的房间仍在', P + 'match/status/get'); ok('a 的房间不受影响', z.data?.multiLtRoomSnapshot?.roomId === id);
  }
} else {
  const mk = await call('b', '建房', P + 'room/create', { type: 1, songId: '442682', groupIds: '[]', inviteUids: '[]' });
  const snap = mk.data?.multiLtRoomSnapshot, room = mk.data?.success === true && snap?.roomId; if (!room) process.exit();
  const op = (n, o, song, biz) => call('b', n, P + 'match/song/operate', { roomId: room, songId: String(song), bizId: String(biz), operate: o });
  try {
    await op('推歌', 1, '442760', '0');
    const q = await call('b', '待播', P + 'match/wait/song/list', { roomId: room, page: '{"size":20,"cursor":""}' });
    const L = q.data?.songLists ?? [], mine = L.find(x => String(x.songInfo.resourceId) === '442760');
    if (mine) await op('顶歌', 2, 442760, mine.songInfo.bizId);
    await op('点亮', 3, 442682, snap.roomPlaySongInfo?.playSong?.songBizId ?? L[0]?.songInfo.bizId);
    await call('b', '聊天', '/api/middle/im/chatroom/send', { chatroomId: String(snap.multiRoomInfoDTO.chatRoomId), msgType: 0, clientExt: JSON.stringify({ bizType: 'listenTogether', ltType: 'MULTI_MATCH_SONG', roomId: room }), msgBody: JSON.stringify({ msg: '测试', msgType: 0 }) });
    await call('b', '聊天记录', P + 'match/msg/history', { roomId: room, direction: 0, page: '{"size":20}' });
    if (mine) await op('撤回', 7, 442760, mine.songInfo.bizId);
    await op('切歌', 4, 442682, snap.roomPlaySongInfo?.playSong?.songBizId ?? L[0]?.songInfo.bizId);
  } finally { await call('b', '退房', P + 'match/exit', { roomId: room, exitType: 'NORMAL_END' }); }
}
await call('b', 'b 的最终状态', P + 'match/status/get');
