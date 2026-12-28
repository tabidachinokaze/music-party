// 网易云 eapi 最小客户端。请求格式参照 ncm-api-rs 的 src/request.rs 与 src/crypto.rs。
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';

export const STORE = path.join(process.env.LOCALAPPDATA ?? '', 'music-party', 'accounts');
const hex = n => crypto.randomBytes(n).toString('hex');

/** 新设备身份。每个账号固定用一套，登录后随账号保存，避免每次请求都像换了设备。 */
export const newDevice = () => ({
  os: 'pc', appver: '3.1.17.204416', osver: 'Microsoft-Windows-10-Professional-build-19045-64bit',
  channel: 'netease', deviceId: hex(26).toUpperCase(), _ntes_nuid: hex(16), WEVNSM: '1.0.0', __remember_me: 'true',
});

const jar = o => Object.entries(o).map(([k, v]) => `${encodeURIComponent(k)}=${encodeURIComponent(v)}`).join('; ');

export async function eapi(uri, data, cookies) {
  const header = {
    osver: cookies.osver, deviceId: cookies.deviceId, os: cookies.os, appver: cookies.appver, versioncode: '140', mobilename: '',
    buildver: String(Math.floor(Date.now() / 1000)), resolution: '1920x1080', __csrf: cookies.__csrf ?? '', channel: cookies.channel,
    requestId: `${Date.now()}_${String(crypto.randomInt(1000)).padStart(4, '0')}`,
  };
  if (cookies.MUSIC_U) header.MUSIC_U = cookies.MUSIC_U;
  const text = JSON.stringify({ ...data, e_r: false, header });
  const digest = crypto.createHash('md5').update(`nobody${uri}use${text}md5forencrypt`).digest('hex');
  const c = crypto.createCipheriv('aes-128-ecb', 'e82ckenh8dichen8', null);
  const params = (c.update(`${uri}-36cd479b6b5-${text}-36cd479b6b5-${digest}`, 'utf8', 'hex') + c.final('hex')).toUpperCase();
  const res = await fetch('https://interfacepc.music.163.com/eapi/' + uri.slice(5), {
    method: 'POST', signal: AbortSignal.timeout(15000), body: new URLSearchParams({ params }),
    headers: { Cookie: jar({ ...cookies, ...header }), 'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Safari/537.36 Chrome/91.0.4472.164 NeteaseMusicDesktop/3.1.17.204416' },
  });
  const set = {};
  for (const line of res.headers.getSetCookie()) {
    const m = /^([^=;]+)=([^;]*)/.exec(line);
    if (m && m[2] && !/max-age=0(;|$)/i.test(line)) set[m[1].trim()] = decodeURIComponent(m[2]);
  }
  const raw = await res.text();
  let body; try { body = JSON.parse(raw); } catch { body = { code: -1, message: `HTTP ${res.status}，响应不是 JSON（${raw.length} 字节）` }; }
  return { body, set, http: res.status, headers: Object.fromEntries([...res.headers].filter(([k]) => k !== 'set-cookie')) };
}

/** 保存一个账号：只允许当前 Windows 用户读取；先写临时文件再替换，并留一份备份。 */
export function save(slot, record) {
  fs.mkdirSync(STORE, { recursive: true });
  const who = `${process.env.USERDOMAIN ?? process.env.COMPUTERNAME}\\${process.env.USERNAME}`;
  execFileSync('icacls', [STORE, '/inheritance:r', '/grant:r', `${who}:(OI)(CI)F`], { stdio: 'ignore' });
  const file = path.join(STORE, `${slot}.json`), tmp = file + '.tmp', text = JSON.stringify(record, null, 2);
  if (fs.existsSync(file)) fs.copyFileSync(file, path.join(STORE, `${slot}.${Date.now()}.old.json`));
  fs.writeFileSync(tmp, text); fs.renameSync(tmp, file); fs.writeFileSync(path.join(STORE, `${slot}.bak.json`), text);
  if (JSON.parse(fs.readFileSync(file, 'utf8')).cookies.MUSIC_U !== record.cookies.MUSIC_U) throw new Error('写入后读回不一致');
}

export function load(slot) {
  const f = path.join(STORE, `${slot}.json`);
  return fs.existsSync(f) ? JSON.parse(fs.readFileSync(f, 'utf8')) : null;
}

export async function whoami(cookies) {
  const { body } = await eapi('/api/w/nuser/account/get', {}, cookies);
  return body?.profile?.userId ? { uid: String(body.profile.userId), nickname: body.profile.nickname } : null;
}
