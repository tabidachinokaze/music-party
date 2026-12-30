# 实时事件、成员快照与同步

[接口总览](README.md) · [字段字典](MODELS.md) · [错误与状态](ERRORS.md) · [请求与响应样例](examples.json)

消息通道负责通知，业务接口提供可复查的状态。下表按数据来源区分各类变化。

| 数据 | 触发或来源 | 缺失、乱序或恢复时的依据 |
| --- | --- | --- |
| 匹配 | Mini 匹配通知 | 核对本次请求、通知时间与房间状态 |
| 私信 | Mini 私信通知 | 查询当前对端的历史和未读统计 |
| 多人在线成员 | 云信 NIM 聊天室 30005 快照 | 查询房间状态及成员目录 |
| 播放时间线 | [房间心跳](MULTIPLAYER.md#heartbeat) | 房间快照和较新版本的播放信息 |
| 房间聊天 | [聊天记录](MESSAGING.md#chat-history) | 按会话和游标补齐记录 |
| 上传 | [NOS 分片回执](MEDIA.md#upload-part) | 服务端已确认字节及续传上下文 |

## 通道授权

<a id="mini-token"></a>

### 申请匹配与私信通道凭据

`POST /api/middle/im/token/get` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `bizTag: string` 为 `platform`。 |
| 响应 | `data.accId: string`、`data.token: string`。 |
| 约束 | 匹配和私信共用 Mini 通知通道，按业务类型分流。 |
| 异常 | 凭据缺失或账号已变更时不能继续使用原连接。 |
| 关联 | [查询当前账号](AUTH.md#account) · [提交匹配](MULTIPLAYER.md#match) · [读取与一个对端的私信](MESSAGING.md#history) |
| 样例键 | `mini-token` |

<a id="room-token"></a>

### 申请多人聊天室凭据

`POST /api/middle/im/token-and-chatroom-addr/get` · 登录 · 收到过真实推送

| 项目 | 说明 |
| --- | --- |
| 请求 | `bizName: string` 取 `music_listenTogether`，`roomId: ID` 在此处传聊天室 `chatRoomId`，`appType: string` 取 `"6"`。 |
| 响应 | `data.accId: string`、`data.token: string`，对应云信账号与聊天室授权。 |
| 约束 | 先从快照确认业务房间及其聊天室。授权成功仅代表获得通道凭据。 |
| 异常 | 账号或房间失效后重新确认上下文。不能用业务房间 ID 替代这里的聊天室 ID。 |
| 关联 | [查询当前房间或恢复关系](MULTIPLAYER.md#room-status) · [查询云信聊天室接入地址](#nim-address) · [读取房间成员目录](MULTIPLAYER.md#members) |
| 样例键 | `room-token` |

<a id="nim-address"></a>

### 查询云信聊天室接入地址

`GET https://lbs.netease.im/lbs/webconf.jsp` · 应用标识 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | 查询参数 `appkey: string` 为对应云信应用标识。 |
| 响应 | `common.link: string[]` 包含接入地址，聊天室使用 `chatwl` 类地址。 |
| 约束 | 仅用于云信通道发现，未提供业务会话或歌曲信息。 |
| 异常 | 地址列表不可用时无法据此确认聊天连接已建立。 |
| 关联 | [申请多人聊天室凭据](#room-token) |
| 样例键 | `nim-address` |

<a id="match-events"></a>

## 匹配通知

`msgType` 为 132 或 133，`bizType` 为 `music_listenTogether_multi_match_song`。`serverExt` 和内部 `data` 可能已解析为对象，也可能是 JSON 字符串。按子类型解释。

| serverExt.subType | 可用字段 | 含义 |
| --- | --- | --- |
| `STRANGER_MULTI_MATCH_WAIT_ACK` | `data.roomId: RoomID` | 房间等待确认。有效的本次匹配才能发[加入请求](MULTIPLAYER.md#join)，邀请人使用 `"0"` |
| `STRANGER_MULTI_MATCH_FAILED` | `data.failedType?: string` | 本次匹配失败，不会由此产生有效的入房关系 |

通知可能先于[匹配请求](MULTIPLAYER.md#match)回包到达。按账号、尝试和 `startMatchTimeMills` 核实归属。取消、换号或已开始下一次尝试后，不接受旧通知。等待匹配和等待入房确认分别可能超时。

实测一次成功匹配，提交回包有开始时间，待确认通知中未读到开始或发送时间。客户端在发送请求时记录单调时钟时间，接收时立即打时间标记，只在本轮有效期间采用通知。若服务端给出时间，还要对照提交回包。私信的合并刷新不延迟匹配处理。

<a id="private-events"></a>

## 私信通知

`msgType` 为 132 或 133，`bizType` 为 `music_communication_realtime_msg_notice`。`serverExt.data` 是 Base64 编码的 GZIP 数据，解压后得到 JSON。先限制输入和解压体积，再解析并核对账号。样例的 `decodedData` 直接给出解码结果。

| 解码字段 | 类型与约束 |
| --- | --- |
| `scene`、`channelId` | `int` 为 1，`ID` 为会话对端 |
| `targetUserList` | 可为空或编码的账号列表，有明确收件人时核对当前 UID |
| `senderUserId`、`msgBody.sender.user.userId` | 发送者 ID，区分对端消息和自己发送的同步记录 |
| `msgBody.msgId`、`msgBody.msgTime` | 服务端消息身份及毫秒时间。传输层投递编号不能代替消息 ID |
| `msgBody.msgType` | 内层消息类型，99 可表示变更。变更事件可重用原消息 ID |
| `msgBody.text.textBody`、`msgBody.briefText` | 可能只有摘要，正文及附件以私信历史为准 |

消息按账号、对端和真实消息 ID 关联。重复通知不能重复累加同一条消息。变更通知要求复核现有记录。通知连接成功不能证明自己已在网易云上报在线。收到通知也不能自动代表[已读确认](MESSAGING.md#read)。

<a id="member-events"></a>

## 云信 30005 成员快照

通过账号和聊天室凭据加入对应聊天室。消息的 `custom` 或扩展对象可含 `serverExt`，也可能包装在 `remoteExtension.serverExt`。`serverExt.type=30005` 时，解出 `serverExt.content` 的对象或 JSON 字符串。

| 字段 | 含义 |
| --- | --- |
| `roomId?: RoomID` | 业务房间。存在时必须匹配，缺失时依据当前有效聊天室订阅确定上下文 |
| `version?: int`、`serverSeq?: int` | 成员版本，缺少有效版本时参考服务端序号。仅在同一房间的成员数据之间比较 |
| `onlineNums?: int` | 已知在线人数，可先于完整成员资料到达 |
| `onlineUserInfos?: Member[]` | 本次携带的成员。按 UID 去重，显式空数组和缺失字段含义不同 |
| `currentSongBizId?`、`nextSongBizId?` | 相关推荐 ID，无法提供完整的播放进度或队列 |

已有真实样本中 `onlineNums=5` 且同条消息取得 5 名有效成员。这个样本不能保证每次人数与资料条数相等。`30005` 只作为成员更新依据，不能据此构造聊天消息或推断最新播放进度。

## 时间线与乱序

- 心跳间隔 `heartBeatDuration` 使用秒。`playedTime` 与 `songDuration` 的单位为毫秒。可用 `min(songDuration, playedTime + 采样后经过的毫秒数)` 估计正常推进的播放位置，前提是同一推荐仍有效且时长已知。
- 房间变更、会话失效或业务码 488 后，来自旧房间的心跳和通知不再有效。重连时以服务端状态为准。
- 播放版本、成员版本和消息时间是三套不同的排序依据。对同一播放版本，还要区分采样时刻，不能仅按网络返回的先后决定新旧。
- [事件样例](examples.json)中 `members-partial` 和 `members-complete` 的人数相同，第二次事件才补齐另一位成员。`match-ready` 与 `match-failed` 是互斥场景。
