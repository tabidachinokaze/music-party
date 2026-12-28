// 查询两个号当前是否在房间（只读）
import { load, eapi } from './ncm.mjs';
for (const w of ['a', 'b']) { const { body } = await eapi('/api/listen/together/multi/match/status/get', {}, load(w).cookies); const s = body.data?.multiLtRoomSnapshot; console.log(w, body.code, s ? `在房间 尾号${s.roomId.slice(-6)} 在线${s.multiLtRoomUserAgg?.onlineNums} 待播${s.roomPlaySongInfo?.waitSongCount}` : '不在房间'); }
