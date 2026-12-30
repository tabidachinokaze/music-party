# 多人一起听

[接口总览](README.md) · [字段字典](MODELS.md) · [错误与状态](ERRORS.md) · [请求与响应样例](examples.json)

本文覆盖网易云多人房间。业务房间 ID、云信聊天室 ID 和推荐 ID 分别标识房间、消息通道和单次推荐。双人一起听和跟听使用不同协议。`isFLT=true` 的跟听邀请采用 `/api/follow/listen/room/info/h5` 预览，不适用本章的多人加入流程。

## 从邀请到入房

- 多人分享地址形如 `https://st.music.163.com/listen-together/multishare/index.html?roomId={roomId}&inviterUid={uid}&isFLT=false`。原生分享可用 `orpheus://nm/multiListenTogether/joinRoom`，其邀请人字段为 `inviterId`。私信内嵌的分享地址见[消息协议](MESSAGING.md#invitation)。
- 预览返回 `AVAILABLE` 后仍需登录并确认加入。成功以 `data.success=true` 和返回的房间 ID 为准。创建者、邀请者、推荐者的 UID 可以不同。
- 匹配流程先建立[匹配通知](EVENTS.md#match-events)订阅，再发起匹配。服务端接受请求后进入等待。收到本次待确认通知才对指定房间发加入请求。取消后的迟到通知不再有效。
- 恢复既有房间时，检查账号、`RECONNECT_SUCCESS` 和快照中的房间 ID。需要重新匹配时，先以 `CHANGE_ROOM` 退出旧房间。普通离房使用 `NORMAL_END`。

## 时间线和成员

`roomPlaySongInfo` 是播放时间线。`multiLtRoomUserAgg` 提供在线人数和可能不完整的资料，`multiRoomInfoDTO` 包含聊天室和创建者信息。成员目录还可能包含已离开者，`totalUserNum` 与 `onlineNums` 的含义不同。心跳、成员事件和聊天记录的更新渠道见[事件](EVENTS.md)。

## 房间和匹配

<a id="preview"></a>

### 查询多人邀请

`POST /api/listen/together/multi/landing/info/get` · 匿名可用 · 匿名实测

| 项目 | 说明 |
| --- | --- |
| 请求 | `roomId: RoomID`、`inviterUid: ID` 从邀请中提取。 |
| 响应 | `data.roomStatus: string`，可带 `inviter`、`others[]`、`songData`、`roomCreator`。 |
| 约束 | `AVAILABLE` 表示可尝试加入。`roomCreator.userId` 或 `.uid` 可以补充创建者身份。 |
| 异常 | `EXPIRED` 表示邀请已失效。预览不能授予成员身份。 |
| 关联 | [确认加入房间](#join) · [发送文本、邀请或文件链接](MESSAGING.md#send-text) |
| 样例键 | `preview` |

<a id="create"></a>

### 创建多人房间

`POST /api/listen/together/multi/room/create` · 登录 · 有建房被拒的实测记录

| 项目 | 说明 |
| --- | --- |
| 请求 | `type: int` 为 `1` 私密好友房或 `2` 公开好友房，`songId: ID` 必须非零，`groupIds, inviteUids: JSON<ID[]>`，`checkToken: string`。 |
| 响应 | `data.success: bool`，成功可返回 `data.multiLtRoomSnapshot: RoomSnapshot`。 |
| 约束 | 初始歌曲需满足建房条件。两个列表无成员时传字符串 `"[]"`。 |
| 异常 | 曾观测到 `songId=0` 返回 `MULTI_SONG_NOT_SATISFIED`。成功权限组合待实测。 |
| 关联 | [查询当前房间或恢复关系](#room-status) · [同步房间播放进度](#heartbeat) · [提交匹配](#match) |
| 样例键 | `create` |

<a id="match"></a>

### 提交匹配

`POST /api/listen/together/multi/match` · 登录 · 已实测提交并收到待确认通知

| 项目 | 说明 |
| --- | --- |
| 请求 | `songId: ID` 为匹配用歌，`checkToken: string`。 |
| 响应 | `data.success: bool`，`data.startMatchTimeMills?: int`、`data.maxWaitTimeMills?: int`，单位均为毫秒。 |
| 约束 | 成功仅表示进入匹配。以服务端开始时间区分新旧尝试，等待匹配事件。 |
| 异常 | 匹配失败、等待超时、加入确认失败是不同结果。 |
| 关联 | [申请匹配与私信通道凭据](EVENTS.md#mini-token) · [确认加入房间](#join) · [取消匹配](#cancel-match) · [查询当前房间或恢复关系](#room-status) |
| 样例键 | `match` |

<a id="cancel-match"></a>

### 取消匹配

`POST /api/listen/together/multi/match/cancel` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | 无业务参数。 |
| 响应 | 检查 `code: int` 和可选的 `data.success: bool`。 |
| 约束 | 作用于匹配等待过程。已加入房间时应分别核对房间状态。 |
| 异常 | 超时后查询状态，避免把迟到的匹配通知当成新结果。 |
| 关联 | [提交匹配](#match) · [查询当前房间或恢复关系](#room-status) · [退出房间](#leave) |
| 样例键 | `cancel-match` |

<a id="join"></a>

### 确认加入房间

`POST /api/listen/together/multi/match/ack` · 登录 · 已实测邀请加入和匹配加入

| 项目 | 说明 |
| --- | --- |
| 请求 | `roomId: RoomID`、`inviterUid: ID`、`agree: bool` 取 `true`、`checkToken: string`。 |
| 响应 | `data.success: bool`，`data.multiLtRoomSnapshot: RoomSnapshot`。 |
| 约束 | 邀请加入使用分享中的邀请人 ID。匹配确认使用通知对应的房间及 `inviterUid="0"`。 |
| 异常 | `success` 未明确为真或快照房间与目标不符时不能确认加入。 |
| 关联 | [查询多人邀请](#preview) · [提交匹配](#match) · [查询当前房间或恢复关系](#room-status) · [同步房间播放进度](#heartbeat) |
| 样例键 | `join`、`match-ack` |

匹配结果可以是允许陌生人加入的公开好友房（`roomBizType=2`，已实测），也可以是匹配房（`roomBizType=3`）。客户端结合本次加入方式决定是否提供“换一间”，保留服务端返回的房间类型。

<a id="room-status"></a>

### 查询当前房间或恢复关系

`POST /api/listen/together/multi/match/status/get` · 登录 · 恢复有实测

| 项目 | 说明 |
| --- | --- |
| 请求 | 无业务参数，取当前账号所属关系。 |
| 响应 | `data.status: string`，`data.multiLtRoomSnapshot?: RoomSnapshot 或 null`。 |
| 约束 | 快照可包含播放、在线成员、聊天室、创建者和标签。成功恢复对应 `RECONNECT_SUCCESS`。 |
| 异常 | `302` 见会话失效。缺少快照无法确认房间，不能当作成功入房。 |
| 关联 | [确认加入房间](#join) · [同步房间播放进度](#heartbeat) · [读取房间成员目录](#members) · [申请多人聊天室凭据](EVENTS.md#room-token) |
| 样例键 | `room-status` |

<a id="heartbeat"></a>

### 同步房间播放进度

`POST /api/listen/together/multi/match/heartbeat` · 登录 · 跟随播放有实测

| 项目 | 说明 |
| --- | --- |
| 请求 | `roomId: RoomID`。 |
| 响应 | `data.heartBeatDuration: int` 为秒，`data.roomPlaySongInfo: RoomPlayback`，其中 `playedTime` 和 `songDuration` 为毫秒。 |
| 约束 | 同一房间比较播放版本及采样先后。`nextSongs` 只含近期摘要。 |
| 异常 | 业务码 `488` 表示房间失效，旧时间线不可继续使用。 |
| 关联 | [查询当前房间或恢复关系](#room-status) · [查询待播推荐](#queue) · [查询已播推荐](#played) |
| 样例键 | `heartbeat` |

<a id="leave"></a>

### 退出房间

`POST /api/listen/together/multi/match/exit` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `roomId: RoomID`，`exitType: string` 为 `NORMAL_END` 或 `CHANGE_ROOM`。 |
| 响应 | `data.success: bool`，明确为真才确认退出。 |
| 约束 | 更换房间时在旧房退出成功后再开始新匹配。 |
| 异常 | 断线或回执不明时通过账号状态确认关系。 |
| 关联 | [查询当前房间或恢复关系](#room-status) · [提交匹配](#match) |
| 样例键 | `leave`、`change-room` |

## 成员和推荐

<a id="members"></a>

### 读取房间成员目录

`POST /api/listen/together/multi/match/room/user/list` · 登录 · 目录和详情有样本

| 项目 | 说明 |
| --- | --- |
| 请求 | `roomId: RoomID`。 |
| 响应 | `data.multiLtRoomUserDTOList: RoomMember[]`、`data.totalUserNum: int`。每项包括 `userId`、`nickname`、`avatarUrl`、`rcmdSongCount`、`likeCount`、`follow`、`leave`。 |
| 约束 | 使用 `userId` 关联成员详情。推荐数以 `rcmdSongCount` 为准，包括 0。 |
| 异常 | 仅从在线快照无法恢复所有离开者或完整统计。 |
| 关联 | [查询成员及其推荐](#member-tracks) · [查询当前房间或恢复关系](#room-status) · [申请多人聊天室凭据](EVENTS.md#room-token) |
| 样例键 | `members` |

<a id="member-tracks"></a>

### 查询成员及其推荐

`POST /api/listen/together/multi/match/room/user/info` · 登录 · 分页有实测

| 项目 | 说明 |
| --- | --- |
| 请求 | `roomId: RoomID`、`userId: ID`、`page: JSON<{size: int, cursor: string}>`。首批 `cursor=""`。 |
| 响应 | `data.multiLtRoomUserDTO: RoomMember`，`data.songInfoVo.songLists: Recommendation[]`，分页取 `data.songInfoVo.page`。 |
| 约束 | 记录的 `status=0` 为待播，`1/2` 为已播。当前曲与推荐按业务 ID 关联。在同一成员的实测中，每批 1000 条共取到 7859 条，单批请求 8000 条时返回空结果。 |
| 异常 | 超大批次的空结果不能据此推断无记录。未知状态值保留原值。 |
| 关联 | [读取房间成员目录](#members) · [查询待播推荐](#queue) · [查询已播推荐](#played) |
| 样例键 | `member-tracks` |

<a id="queue"></a>

### 查询待播推荐

`POST /api/listen/together/multi/match/wait/song/list` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `roomId: RoomID`、`page: JSON<{size: int, cursor: string}>`。首批空游标，样例每批 20 条。 |
| 响应 | `data.songLists: Recommendation[]`、`data.page: Page`，可能附带 `data.roomTagList`。 |
| 约束 | 首批可能含正在播放的推荐。用 `songInfo.bizId` 对照当前 `songBizId`，同曲不同推荐分别保留。 |
| 异常 | `more=true` 却无新游标时，现有批次不足以证明已读完。 |
| 关联 | [同步房间播放进度](#heartbeat) · [查询已播推荐](#played) · [对推荐执行操作](#room-operate) |
| 样例键 | `queue` |

<a id="played"></a>

### 查询已播推荐

`POST /api/listen/together/multi/match/played/song/list` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `roomId: RoomID`、`sort: int` 取 `2`，`page: JSON<{size: int, cursor: string}>`。 |
| 响应 | `data.songLists: Recommendation[]`、`data.page: Page`。 |
| 约束 | `sort=2` 按 `playEnd` 倒序。每批续用上一次的游标。跨批次按推荐 ID 去重。 |
| 异常 | 失败或游标异常时不能视为完整历史。 |
| 关联 | [查询待播推荐](#queue) · [查询成员及其推荐](#member-tracks) · [同步房间播放进度](#heartbeat) |
| 样例键 | `played` |

<a id="recommendation"></a>

### 查询单次推荐的互动状态

`POST /api/listen/together/multi/played/song/info` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `roomId: RoomID`、`songBizId: ID` 为本次推荐 ID。 |
| 响应 | `data.liked: bool` 为当前账号的房间点赞状态，`data.songInfo.zanCnt: int` 为该次推荐点赞数。 |
| 约束 | 按账号、房间和推荐关联。与曲库个人喜欢分别取数。放过的推荐实测 `liked` 一律为 true，没人点赞的也是，不能当作自己点过赞。 |
| 异常 | 换曲后原推荐返回的计数仍只属于原推荐。 |
| 关联 | [对推荐执行操作](#room-operate) · [同步房间播放进度](#heartbeat) · [读取个人喜欢的歌曲 ID](LIBRARY.md#likes) |
| 样例键 | `recommendation` |

<a id="room-operate"></a>

### 对推荐执行操作

`POST /api/listen/together/multi/match/song/operate` · 登录 · 推歌、切歌有实测

| 项目 | 说明 |
| --- | --- |
| 请求 | `roomId: RoomID`、`songId: ID`、`bizId: ID`、`operate: int`、`checkToken: string`。操作值和目标见本章操作码表。 |
| 响应 | `data.failedCode?: int`、`data.result?: bool`、`data.failedMsg?: string`，切歌可返回 `data.roomSongInfo`。 |
| 约束 | 写入前检查当前房间和推荐归属，响应后以服务端时间线与队列为准。 |
| 异常 | 各操作成功条件不同。提交结果不明确时重新查对应记录，避免重复推歌或点赞。 |
| 关联 | [查询待播推荐](#queue) · [同步房间播放进度](#heartbeat) · [查询单次推荐的互动状态](#recommendation) · [添加或取消个人喜欢](LIBRARY.md#like) |
| 样例键 | `room-operate`、`promote`、`applaud`、`skip`、`favorite-activity`、`remove-recommendation` |

## 操作码与确认规则

同一个 `songId` 可在房间出现多次。对已有推荐操作时，同时核对 `roomId`、`songId` 和 `bizId`。后者取自 `playSong.songBizId` 或 `songInfo.bizId`。

| operate | 操作 | 对象及限制 | 业务确认 | 样例键 |
| --- | --- | --- | --- | --- |
| 1 | 推歌 | 新推荐，`bizId="0"` | `failedCode=0` | `room-operate` |
| 2 | 顶歌 | 指定待播推荐，顺序由服务端决定 | 规则 A | `promote` |
| 3 | 房间点赞 | 当前推荐，可重复操作 | 规则 A | `applaud` |
| 4 | 请求切歌 | 当前推荐，成功后按时间线复核 | `failedCode=0` | `skip` |
| 5 | 个人喜欢动态 | 新增[个人喜欢](LIBRARY.md#like)成功后，账号、房间和当前推荐仍一致 | `failedCode=0` 且 `result` 未明确为假 | `favorite-activity` |
| 7 | 删除推荐 | 仅本人提交且仍在待播的记录 | 规则 A | `remove-recommendation` |

公开好友房里，同一个人推歌有一分钟间隔。实测开房后可以立刻推第一首，紧接着推第二首返回 `failedCode=10000`、`result=false`，`failedMsg` 为“1分钟后可以将这首歌推到播放列表哦”。从收到上一首的结果起隔 61 秒再推，连续两次都成功。私密好友房和匹配房没有专门测过。

规则 A 要求 `data.failedCode=0` 或 `data.result=true`，显式 `data.result=false` 优先判为失败。各操作仍须先通过通用业务码检查。操作 5 被拒绝不会撤销已成功的个人喜欢。房间角色、歌曲权限和服务端风控也会影响操作结果，现有样本不足以给出完整的角色权限矩阵。

## 能力边界

`/api/listen/together/multi/invite` 请人进房：`roomId`，`groupIds` 为 `"[]"`，`inviteUids` 为 JSON 文字如 `"[123]"`，不需要 `checkToken`。网易云以邀请人的名义发一张“加入多人一起听”的私信卡片，成功为 `code=200` 且 `data.result=true`（已实测）。一次请多人、`groupIds` 的取值没有试过。被拒绝时可改为[私信发送分享链接](MESSAGING.md#send-text)。多人时间线由服务端决定，现有协议未提供将个人暂停或任意跳转同步给所有成员的命令。
