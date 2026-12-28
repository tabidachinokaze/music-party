// 检查已保存的登录是否有效。只输出昵称与状态，不输出凭据。
import { load, whoami } from './ncm.mjs';
for (const slot of ['a', 'b']) {
  const r = load(slot);
  if (!r) { console.log(slot, '未保存'); continue; }
  try { const me = await whoami(r.cookies); console.log(slot, me?.uid === r.uid ? '有效' : '已失效', r.nickname); }
  catch (e) { console.log(slot, '查询失败', e.message); }
}
