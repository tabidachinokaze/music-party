# 字段字典与关联关系

[接口总览](README.md) · [数据样例](examples.json) · [状态与错误](ERRORS.md)

本文按网易云响应中的字段名描述对象。`Song`、`RoomPlayback` 等名称便于引用。除接口明确要求的确认字段外，服务端可能按权限、资源类型和数据完整度省略部分属性。任何 ID 都应保留原始精度。

## 先确定要关联的对象

| 对象 | 关联方式 | 样例中的区别 |
| --- | --- | --- |
| 用户 | `profile.userId`、`creator.userId`、`sendUid`、`rcmdUid` 和成员 `uid / userId` 共用用户 ID | `1101` 为本人，`1102` 同时是推荐人和私信对端 |
| 歌曲 | `Song.id`、`trackIds[].id`、`playSong.songId`、`songInfo.resourceId` | `4101` 在歌单、收藏和多条推荐中出现 |
| 推荐 | `roomId` 加 `playSong.songBizId` 或 `songInfo.bizId` | `7101` 是当前推荐，`7102` 是另一人推荐的同一首歌 |
| 房间 | `roomId` 用于房间业务，`multiRoomInfoDTO.chatRoomId` 用于聊天室 | `room_demo` 对应聊天室 `8101` |
| 私信会话 | 当前账号 UID 加对端 UID | 对端发送和自己回复属于同一会话 |
| 消息 | 会话内服务端 `msgId` 或 `id` | 通知中的 `9101` 对应私信历史中的 `9101` |
| 表情 | `emojiGroupId` 标识组，`emojiId` 标识表情，`picId` 标识图片 | `"-1"` 可以是组 ID。表情 ID 为 `"0"` 时可能只是一张普通图片 |

## 账号、歌曲与曲库

| 对象 | 字段及类型 | 说明 |
| --- | --- | --- |
| Profile | `userId: ID`、`nickname: string`、`avatarUrl: string` | 账号、创建者、发件人与收件人可能只返回部分资料 |
| Song | `id: ID`、`name: string`、`ar: Artist[]`、`al: Album`、`dt: int` | 歌手、专辑、时长也可使用 `artists`、`album`、`duration`。时长为毫秒 |
| Artist | `id?: ID`、`name: string`、`alias?: string[]`、`picUrl?: string`、`img1v1Url?: string` | 歌曲署名可仅有名字。搜索结果中的同名对象按 ID 区分 |
| Album | `id: ID`、`name: string`、`picUrl?: string`、`artists?: Artist[]`、`size?: int` | 歌曲内嵌专辑可能比目录和详情字段少 |
| Playlist | `id: ID`、`name: string`、`coverImgUrl?: string`、`creator: Profile`、`trackCount: int`、`specialType: int` | 详情可带 `trackIds: {id: ID}[]` 与 `tracks: Song[]`，完整曲序和已获取的详情条数可能不同 |
| 音源条目 | `id: ID`、`url: string 或 null`、`freeTrialInfo?: object 或 null` | 资源存在、音源可访问、可完整收听是三种不同条件 |
| 歌词 | `lrc.lyric?: string`、`tlyric.lyric?: string`、`nolyric?: bool` | 各轨可缺失。时间标签和偏移量见[歌词接口](MUSIC.md#lyrics) |

## 多人房间与推荐

| 对象 | 字段及类型 | 说明 |
| --- | --- | --- |
| RoomSnapshot | `roomId: RoomID`、`multiLtRoomUserAgg?: object`、`multiRoomInfoDTO?: object`、`roomPlaySongInfo?: RoomPlayback`、`roomTagList?: array` | 成员聚合、房间资料和播放快照可以分别缺失 |
| multiRoomInfoDTO | `chatRoomId: ID`、`creatorId?: ID`、`roomBizType?: int`、`roomUsers?: Member[]`、`roomTagList?: array` | 1 私密好友，2 公开好友，3 公开匹配。未知值保留。兼容字段 `roomInfo` |
| multiLtRoomUserAgg | `onlineNums?: int`、`onlineUserInfos?: Member[]` | 在线数和本次携带的成员资料数允许不同。兼容字段 `roomUserList` |
| Member | `uid: ID`、`nickname?: string`、`avatar?: string` | 可遇到 `userId`、`nickName`、`avatarUrl`。缺失头像、缺失昵称不代表离房 |
| RoomMember | `userId: ID`、`nickname?: string`、`avatarUrl?: string`、`rcmdSongCount: int`、`likeCount: int`、`follow: bool`、`leave: bool` | 成员目录或单人详情中的资料，可能包含已离开者 |
| RoomPlayback | `version: int`、`playedTime: int`、`songDuration: int`、`playSong: QueueSong 或 null`、`nextSongs?: QueueSong[]`、`forceSync?: bool`、`waitSongCount?: int`、`playingSongZanCnt?: int` | 缺失时间线与明确没有当前曲不同。近期推荐摘要的长度不一定等于待播总数 |
| QueueSong | `songId: ID`、`songBizId: ID`、`songRcmdUid: ID` | 推荐人 `"0"` 表示系统推荐。其他推荐人可已离房或尚未出现在成员资料中 |
| Recommendation | `songInfo: object`、`rcmdUid?: ID`、`nickname?: string`、`selfRcmd?: bool`、`liked?: bool`、`status?: int` | 成员详情中的 `status` 为 0 待播、1 或 2 已播。不同接口可能在切歌瞬间短暂重叠 |
| songInfo | `resourceId: ID`、`bizId: ID`、`title?: string`、`artistName?: string[]`、`coverUrl?: string`、`uped?: bool`、`upCnt?: int`、`zanCnt?: int` | `uped` 为是否顶过，`upCnt` 为顶歌数，`zanCnt` 为房间点赞数。未返回计数不等于 0 |
| Page | `more: bool`、`cursor?: string 或 null` | 队列、聊天和表情读取 `data.page`，单个成员的推荐读取 `data.songInfoVo.page` |

## 消息与媒体

| 对象 | 字段及类型 | 说明 |
| --- | --- | --- |
| RoomMessage | `roomId?: RoomID`、`sendUid: ID`、`sendTime: int`、`nickname?: string`、`avatarUrl?: string`、`msgType: int`、`interactType?: int`、`onlyCanSeeUserIds?: ID[]` | 房间消息按所属房间和允许接收者过滤 |
| 房间正文 | `imChatRoomMsgBody.text?: string`、`mainStateText?: string`、`emoji?: Emoji`、`msgRichText.contentTextList?: array` | 富文本片段可含 `text`、`highLighted`、`orpheus`。关联资源可另见 `resourceInfo`。`mainStateText` 是短句，但切歌成功的消息（`msgType=1`、`interactType=4`、`subType=0`）实测把歌名写成了用户名，歌名以 `text` 或 `resourceInfo.title` 为准。点赞消息（`interactType=3`）的 `text` 每次说法不同，短句固定为“点赞了歌曲” |
| Conversation | `fromUser, toUser: Profile`、`lastMsg: object 或 string`、`lastMsgTime: int`、`newMsgCount: int` | 最近一条消息可以来自任一方 |
| PrivateMessage | `id?: ID`、`time: int`、`fromUser, toUser: Profile`、`msg?: object 或 string` | 新式消息可含 `msgBody.msgId`、`msgType`、`body`、`nativeUrl`。按所属消息格式解释 |
| Emoji | `emojiId, emojiGroupId: ID`、`emojiName?: string`、`emojiImgUrl?: string`、`picId?: ID`、`width, height: int`、`format: string` | `name` 也可能提供名称。`enable`、`disabled`、`vipMessage` 可补充限制 |
| UploadGrant | `bucket: string`、`objectKey: string`、`docId: ID`、`token: string`、`channel?: int` | 另见 `key`、`resourceId`、`outerUrl`、`downloadUrl`。上传凭据具有时效性 |

## 时间和单位

| 字段 | 单位或含义 |
| --- | --- |
| `dt`、歌曲 `duration`、`playedTime`、`songDuration` | 毫秒时长或进度 |
| `heartBeatDuration` | 秒，不能直接与进度字段相加 |
| `sendTime`、`msgTime`、私信 `time`、`lastMsgTime`、`startMatchTimeMills` | Unix 毫秒时间戳 |
| `maxWaitTimeMills` | 毫秒时长 |
| 语音 `duration`、视频 `duration` | 语音使用秒，视频使用毫秒 |
| `cursor`、`version`、`serverSeq` | 分页游标、版本或顺序号，作用范围不同，均不代表日期 |
| `fileSize`、分片 `offset` | 字节。列表请求的 `offset` 则是条目偏移量 |
