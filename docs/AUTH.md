# 账号与扫码认证

[接口总览](README.md) · [字段字典](MODELS.md) · [错误与状态](ERRORS.md) · [请求与响应样例](examples.json)

扫码授权涉及一个短期有效的 `unikey` 和一个登录会话。获得授权后，通过账号接口确认用户身份。与账号有关的请求和推送都应能区分所属 UID。

## 授权顺序

1. 申请 `unikey`，将其作为 `codekey` 构成 `https://music.163.com/login?codekey={unikey}`。二维码图像由该地址编码得到。
2. 使用原键查询授权状态。过期后获取新键，旧键的迟到结果不再代表当前授权。
3. 状态为 803 时接收服务端颁发的会话凭据，再查询 `profile.userId`。授权键、二维码图像、会话凭据和用户 ID 含义各异。
4. 会话更换后，重新确定歌单、房间、会话消息及订阅所属的账号。扫码业务码见[异常与状态](ERRORS.md)。

## 接口

<a id="qr-key"></a>

### 申请扫码键

`POST /api/login/qrcode/unikey` · 匿名可用 · 匿名实测

| 项目 | 说明 |
| --- | --- |
| 请求 | `type: int` 固定为 `3`。 |
| 响应 | `code: int`，`unikey: string` 是本次扫码键。 |
| 约束 | 同一授权过程使用同一个键。 |
| 异常 | 缺少 `unikey` 时无法开始状态查询。 |
| 关联 | [查询扫码状态](#qr-check) |
| 样例键 | `qr-key` |

<a id="qr-check"></a>

### 查询扫码状态

`POST /api/login/qrcode/client/login` · 匿名可用 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `key: string` 取申请结果的 `unikey`，`type: int` 为 `3`。 |
| 响应 | `code: int`。800 已过期，801 等待扫码，802 等待授权，803 授权成功。`message?: string` 为补充说明。 |
| 约束 | 成功会话通过响应的会话凭据建立。样例省略响应头。 |
| 异常 | 800 需新键。803 后没有有效会话时，账号身份仍待确认。 |
| 关联 | [申请扫码键](#qr-key) · [查询当前账号](#account) |
| 样例键 | `qr-check` |

<a id="account"></a>

### 查询当前账号

`POST /api/w/nuser/account/get` · 会话相关 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | 无业务参数。 |
| 响应 | `code: int`，`profile?: Profile 或 null`，有效身份取 `profile.userId`，资料可含 `nickname` 和 `avatarUrl`。 |
| 约束 | 检查当前会话归属，可用于写入前确认账号。 |
| 异常 | `302` 或缺少有效 UID 时不能据此执行账号写入。 |
| 关联 | [查询扫码状态](#qr-check) · [查询用户歌单](LIBRARY.md#playlists) · [查询当前房间或恢复关系](MULTIPLAYER.md#room-status) · [查询私信会话](MESSAGING.md#conversations) |
| 样例键 | `account` |

<a id="logout"></a>

### 结束服务端会话

`POST /api/logout` · 登录 · 仅核对路径与请求

| 项目 | 说明 |
| --- | --- |
| 请求 | 无业务参数。 |
| 响应 | 当前只有请求依据，返回字段及成功条件待核实。样例的 `response` 留空。 |
| 约束 | 服务端注销和本地会话清理各自生效，前者需单独确认。 |
| 异常 | 超时后需通过账号状态确认会话是否仍有效。 |
| 关联 | [查询当前账号](#account) |
| 样例键 | `logout` |

## 会话边界

登录会话、IM 凭据和写操作校验值分开使用。`checkToken` 是部分写请求使用的短期校验值，由获得授权的接入服务提供。扫码键和 IM 凭据不能替代它。样例仅保留占位符，未包含可用凭据。
