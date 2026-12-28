# 房间聊天、私信与联系人

[接口总览](README.md) · [字段字典](MODELS.md) · [错误与状态](ERRORS.md) · [请求与响应样例](examples.json)

房间聊天以业务房间 `roomId` 查询历史，以云信 `chatroomId` 投递。私信使用自己的账号 UID 和一个对端 UID 确定会话。通知、发送回执和消息历史可能以不同顺序到达，最终按服务端消息身份核对。

## 房间聊天

<a id="chat-history"></a>

### 读取房间聊天历史

`POST /api/listen/together/multi/match/msg/history` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `roomId: RoomID`，`direction: int` 取 `0`，`page: JSON<{size: int, cursor?: string}>`。 |
| 响应 | `data.records: RoomMessage[]`，`data.page: Page`，记录含 `sendUid`、`sendTime`、`msgType`、`imChatRoomMsgBody` 等。 |
| 约束 | 首批省略游标。读取更早记录时仍使用方向 0，传入上次的游标。 |
| 异常 | 核对记录所属房间和 `onlyCanSeeUserIds`，非空名单限定允许接收者。 |
| 关联 | [查询当前房间或恢复关系](MULTIPLAYER.md#room-status) · [向房间发送文字、图片或表情](#chat-send) |
| 样例键 | `chat-history` |

<a id="chat-send"></a>

### 向房间发送文字、图片或表情

`POST /api/middle/im/chatroom/send` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `chatroomId: ID` 取快照 `multiRoomInfoDTO.chatRoomId`。`msgType: int` 取 `0`，`clientExt: JSON<object>`、`msgBody: JSON<object>`。 |
| 响应 | 检查 `code: int` 和显式失败标记。实际发送者、时间和历史内容由房间历史确认。 |
| 约束 | `clientExt` 含 `bizType="listenTogether"`、`ltType="MULTI_MATCH_SONG"`、`roomId` 及可选的 `emoji`。`msgBody` 含 `msg: string, msgType: 0`。已知文字范围为 1–100 个 UTF-16 单位。 |
| 异常 | 405 发送过频，407 内容未通过。提交后超时需先核对记录。 |
| 关联 | [查询当前房间或恢复关系](MULTIPLAYER.md#room-status) · [读取房间聊天历史](#chat-history) · [申请图片或普通文件上传凭据](MEDIA.md#upload-key) · [分页读取表情](MEDIA.md#emoji-list) |
| 样例键 | `chat-send`、`chat-emoji`、`chat-image` |

## 私信和联系人

<a id="conversations"></a>

### 查询私信会话

`POST /api/msg/private/users` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `offset: int`、`limit: int` 分页，`total: string` 取 `"true"`。 |
| 响应 | `msgs: Conversation[]`，`more?: bool`。每项含 `fromUser`、`toUser`、`lastMsg`、`lastMsgTime`、`newMsgCount`。 |
| 约束 | 从双方中选出与当前用户不同的一方。偏移按返回原始条数推进。 |
| 异常 | 未取完所有批次时，已知会话未读之和不能代表全量。 |
| 关联 | [读取与一个对端的私信](#history) · [确认指定会话已读](#read) · [申请匹配与私信通道凭据](EVENTS.md#mini-token) |
| 样例键 | `conversations` |

<a id="history"></a>

### 读取与一个对端的私信

`POST /api/msg/private/history` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `userId: ID` 为对端。`time: int` 首批为 `0`，后续使用本批最早消息的毫秒时间。`limit: int`、`total: string`。 |
| 响应 | `msgs: PrivateMessage[]`，`more?: bool`。常见字段为 `id`、`time`、`fromUser`、`toUser`、`msg`。 |
| 约束 | 只关联当前账号和该对端的双向记录。时间边界可能重复，用消息 ID 检查重叠。 |
| 异常 | 时间不再推进时不能判定历史已读完。获取历史失败时无法根据此次请求确认已读。 |
| 关联 | [查询私信会话](#conversations) · [确认指定会话已读](#read) · [发送文本、邀请或文件链接](#send-text) · [发送私信媒体](MEDIA.md#send-media) |
| 样例键 | `history` |

<a id="read"></a>

### 确认指定会话已读

`POST /api/communication/msg/unread/count/clean` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `userId: ID` 为单个对端，禁止空目标。 |
| 响应 | `code: int` 为 200 且 `data` 未明确为 `false` 才确认成功。 |
| 约束 | 仅用于实际已读的会话。已读范围以已取得的对端消息为界。 |
| 异常 | 请求失败不能据此减少未读。新的未读记录可能在本次请求期间到达。 |
| 关联 | [读取与一个对端的私信](#history) · [查询私信会话](#conversations) |
| 样例键 | `read` |

<a id="send-text"></a>

### 发送文本、邀请或文件链接

`POST /api/msg/private/send` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `type: string` 取 `text`，`msg: string` 为内容，`userIds: JSON<ID[]>` 为收件人列表。 |
| 响应 | 检查 `code: int`、`blacklist?: ID[]` 及明确的失败标记。接收结果由会话历史核对。 |
| 约束 | 此处仅覆盖单一对端。已知文字范围为 1–500 个 UTF-16 单位。房间邀请使用分享地址，普通文件使用已上传的文件链接。 |
| 异常 | 对端拒收或服务端拒绝与发送超时分别处理。文本接口没有已确认的全局幂等保证。 |
| 关联 | [读取与一个对端的私信](#history) · [查询当前房间或恢复关系](MULTIPLAYER.md#room-status) · [查询多人邀请](MULTIPLAYER.md#preview) · [传输 NOS 分片](MEDIA.md#upload-part) |
| 样例键 | `send-text`、`send-invite`、`send-file-link` |

<a id="presence"></a>

### 查询私信对端在线状态

`POST /api/communication/msg/setting/get` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `userId: ID` 为对端，`scene: int` 取 `1`。 |
| 响应 | `data.online?: bool`，`data.personalHomepage.userProfileData?: Profile`。 |
| 约束 | 仅明确布尔值有效。可选资料的 `userId` 必须与所查对端一致。 |
| 异常 | 字段缺失、非布尔值或查询失败表示未知。`liveOnline`、房间在线人数和 IM 连接状态均不能替代该字段。 |
| 关联 | [查询私信会话](#conversations) · [查询关注关系](#follows) |
| 样例键 | `presence`、`presence-unknown` |

<a id="follows"></a>

### 查询关注关系

`POST /api/user/getfollows/{uid}` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | 路径 `uid: ID` 为账号。`offset, limit: int` 分页，`order: bool` 样例为 `true`。 |
| 响应 | `follow: Profile[]`，`more?: bool`。 |
| 约束 | 关注用户和私信对端用 UID 关联，二者范围可能不同。 |
| 异常 | 关注关系不能推断对端在线或一定可以接收消息。 |
| 关联 | [查询私信对端在线状态](#presence) · [发送文本、邀请或文件链接](#send-text) |
| 样例键 | `follows` |

<a id="invitation"></a>

## 邀请与消息资源

- 可以把已验证的[多人分享地址](MULTIPLAYER.md)作为文本发送给一个对端。生成前先确认目前所在的房间，`inviterUid` 使用发起邀请的账号 UID。分享链接、预览、受邀方确认加入分别属于三个阶段。
- 收到的资源可能位于 `msg`、`msgBody`、`body` 或 `nativeUrl` 中，其中某些值是 JSON 字符串。包装链接的 `url1`、`url2` 或 `url` 可能包含分享目标。只接受可验证的官方多人分享地址和对应加入路由。仅有邀请文案时无法确定房间。
- 旧私信 `msg.type` 和新消息 `msgBody.msgType` 分别解释。新消息类型中 1 为图片或表情，2 为资源，4 为语音，5 为视频，30–48 涵盖音乐资源，49 为文件。没有实际媒体地址时仅能确认元数据。
- 房间聊天使用独立枚举。`msgType` 为 0 时是普通消息，可在 `clientExt.emoji` 附加图片或表情。1 表示互动，2 表示推歌，3 表示通告。互动记录由真实的房间操作产生。

## 消息一致性

同一文本可能连续发送多次。私信优先按真实 `msgId` 或 `id` 区分记录，不能按文字直接合并。房间历史在缺少独立消息 ID 时可用房间、发送者、发送时间关联，同毫秒冲突再检查内容。私信已读边界同时记录最新对端消息时间及该毫秒的所有已读 ID。通知抵达和发送请求返回均不能单独证明对端已读。
