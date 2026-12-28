// 第二个号加入第一个号的房间，只发一次；成功后立即退出。
import { load, eapi } from './ncm.mjs';
const a = load('a'), b = load('b'), P = '/api/listen/together/multi/', sleep = ms => new Promise(r => setTimeout(r, ms));
const st = async x => (await eapi(P + 'match/status/get', {}, x.cookies)).body.data?.multiLtRoomSnapshot;
const s = await st(a); if (!s || String(s.multiRoomInfoDTO.creatorId) !== a.uid || await st(b)) { console.log('条件不满足'); process.exit(); }
await sleep(3000);
const r = await eapi(P + 'match/ack', { roomId: s.roomId, inviterUid: a.uid, agree: true, checkToken: '' }, b.cookies);
console.log('HTTP', r.http, 'code', r.body.code, r.body.message ?? '', 'success', r.body.data?.success, r.body.data?.failedType ?? ''); console.log(JSON.stringify(r.headers));
await sleep(3000); const now = await st(b); console.log('b 当前', now ? '在房间' : '不在房间');
if (now?.roomId === s.roomId) { const m = await st(a); console.log('a 看到在线', m?.multiLtRoomUserAgg?.onlineNums); await sleep(2000); const x = await eapi(P + 'match/exit', { roomId: s.roomId, exitType: 'NORMAL_END' }, b.cookies); console.log('退出', x.body.data?.success); await sleep(1500); console.log('a 房间仍在', (await st(a))?.roomId === s.roomId); }
