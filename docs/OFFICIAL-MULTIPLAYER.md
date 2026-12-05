# 网易云官方多人协议

本文记录官方多人协议的定位依据和各版本的接入过程。查阅现行桌面接口、匹配流程和成员推送时，分别见[接口目录](ui-data/api.md)、[匹配与私信](PROTOCOL-GUIDE.md)和[云信成员快照](LT-IM.md)。

## 官方多人入口

用户要求官方多人房间互通；好友使用官方 App；API 内置在桌面安装包。此前 `listentogether_*` 实测创建双人房间，不适用目标。

2026-09-28 根据用户给出的真实分享链接定位官方多人入口：

`https://st.music.163.com/listen-together/multishare/index.html?roomId=…&inviterUid=…&isFLT=false`

分享页脚本：`https://s7.music.126.net/5ecbb275e35ed4f34abe2fb0/multishare/index.b878cbec.js`。

- 普通多人调用 `/api/listen/together/multi/landing/info/get`，参数 `roomId`、`inviterUid`。
- `isFLT=true` 为另一套“跟听”，调用 `/api/follow/listen/room/info/h5`；当前明确拒绝混用。
- 多人深链为 `orpheus://nm/multiListenTogether/joinRoom`，其中 inviter 参数名转为 `inviterId`。
- 预览响应包含 `roomStatus`、`inviter`、`others`、`songData` 等，**不等同于加入成功**。

官方页面通过 `/api/middle/clientcfg/config/pushed/list`，以 `moduleName=listen_together`、`app=music`、`platform=web`、`keys=[multilisten_app_beta_url]` 返回 Android 安装包地址：

`https://nos.netease.com/music-static/91805039-f569-4445-bc67-ee1306f9c998.apk`

该包仅在本地静态检查，没有运行或安装。SHA-256：`f86580bd4e830d8bafe0ca586d5c12d484f0f3adbb1cd0988a4c099e3f3e565d`。它是官方页面配置的体验包，不能假定与用户当前手机版本完全一致；最终仍需实际账号验收。

## 创建、加入与歌曲操作

端点均在 `/api/listen/together/` 下。参数来自 `classes9.dex` 的 `com.netease.cloudmusic.module.listentogether.api.a1.l` 及其调用方。只记录协议事实，不把反编译源码纳入产品。

| 用途      | 后缀                       | 参数与返回重点                                                              |
| --------- | -------------------------- | --------------------------------------------------------------------------- |
| 多人创建  | `multi/room/create`        | `type`、`songId`、`groupIds`、`inviteUids`、`checkToken`                    |
| 多人加入  | `multi/match/ack`          | `roomId`、`agree=true`、`inviterUid`、`checkToken`                          |
| 当前房间  | `multi/match/status/get`   | 无参数；返回 `status`、`multiLtRoomSnapshot`                                |
| 心跳      | `multi/match/heartbeat`    | `roomId`；返回 `roomPlaySongInfo`、`heartBeatDuration` 等；488 表示房间失效 |
| 推歌/切歌 | `multi/match/song/operate` | `roomId`、`songId`、`bizId`、`operate`、`checkToken`                        |
| 离开      | `multi/match/exit`         | `roomId`、`exitType`（主动离开用 `NORMAL_END`，重新匹配用 `CHANGE_ROOM`）   |
| 多人邀请  | `multi/invite`             | `roomId`、`groupIds`、`inviteUids`；尚未接入发送                            |

创建私密好友房使用 `type=1`，开启「允许陌生人匹配」时使用 `type=2`。两者都需要有效的非零初始歌曲 ID，用户实测 `songId=0` 会返回 `MULTI_SONG_NOT_SATISFIED`。建房时 `groupIds` 和 `inviteUids` 均传 JSON 字符串 `"[]"`。用户可以另行复制链接，也可以选定一个收件人并确认通过私信分享。

0.2.0 首先接入推歌和切歌。目前 `multi/match/song/operate` 使用下列操作值。歌曲 ID 标识曲目，业务 ID 标识本次推荐，同一首歌可在房间队列中出现多次。[请求实现](../src/main/multi-api.ts)

| operate | 动作                           | bizId                     |
| ------- | ------------------------------ | ------------------------- |
| 1       | 推歌到待播列表                 | `0`                       |
| 2       | 顶歌                           | 目标待播条目的业务 ID     |
| 3       | 给当前房间歌曲点赞，可重复点击 | 当前播放条目的业务 ID     |
| 4       | 请求下一首                     | 当前播放条目的业务 ID     |
| 5       | 个人红心成功后发送房间动态     | 当时仍在播放的条目业务 ID |
| 7       | 删除本人推荐的待播歌曲         | 本人推荐条目的业务 ID     |

推歌和切歌需收到 `data.failedCode=0`。操作 2、3、7 接受 `failedCode=0` 或 `result=true`，显式的 `result=false` 优先判为失败。操作 5 要求 `failedCode=0` 且 `result` 未显式返回 false。创建、匹配、加入和离开均要求 `data.success=true`；加入时还要核对返回的房间 ID。[业务响应校验](../src/main/service.ts)

请求校验令牌通过现有上游 `register_checktoken_v3` 获取并留在服务侧。创建、加入或操作被上游拒绝时，界面应保留业务错误。真实账号反馈和模拟流程分别见[验证记录](VALIDATION.md)。

## 快照与同步

`multiLtRoomSnapshot`：

- `roomId`
- `roomPlaySongInfo`：`playSong`、`nextSongs`、`version`、`playedTime`、`songDuration`、`forceSync`、`waitSongCount`
- 歌曲条目：`songId`、`songBizId`、`songRcmdUid`
- **实际 JSON 字段 `multiLtRoomUserAgg`**：`onlineNums`、`onlineUserInfos`（uid/nickname/avatar）。Android 属性名为 `roomUserList`，桌面解析器优先读取官方 JSON 字段，也兼容该别名。
- **实际 JSON 字段 `multiRoomInfoDTO`**：桌面从中读取 `chatRoomId` 和房间类型 `roomBizType`，也兼容 `roomInfo` 别名。[快照解析](../src/shared/multiplayer.ts)

`classes10.dex` 中 `module.n0.y` 的官方播放器逻辑明确将 `heartBeatDuration * 1000` 用于定时，因此**心跳间隔单位为秒**。`playedTime` 直接传给毫秒播放进度接口，因此进度与歌曲时长单位为毫秒。

房间播放以心跳快照同步。成员变化另有云信 30005 推送，房间状态查询补充人数和名单。[成员同步](LT-IM.md)

桌面按版本与采样时间拒绝过期响应，估算请求中点时刻，歌曲加载完成后再对齐进度。加载过程中切歌或离开，旧异步结果不能重新启动播放。音量和暂停仅在本机生效；恢复时跟随房间。多人不发送双人 PLAY/PAUSE/seek 指令。

## 当前证据强度

- 真实官方多人分享预览已读到有效响应，内置请求和 Docker `/api` 均可使用该协议路径。
- 成员列表、加入、推歌、远端换歌、退出已通过模拟协议的 Electron 流程测试。
- 用户已实测恢复房间、邀请链接加入、音乐同步、推歌和请求下一首可用。另有真实多人房间收到云信 30005 成员快照的记录。跨端创建、各角色权限和长期运行仍须按实际场景分别验收。[成员实测](LT-IM.md)

## 房间文字聊天（0.4.0）

官方客户端 `listentogether.chat.send.a` 与 `listentogether.api.e` 明确使用 HTTP 发送接口：

- `/api/middle/im/chatroom/send`
- `chatroomId`：来自当前账号多人快照 `multiRoomInfoDTO.chatRoomId`，与外部一起听 roomId 不同。
- `msgType=0`
- `clientExt`：JSON 文本，包含 `bizType=listenTogether`、`ltType=MULTI_MATCH_SONG`、`roomId`。
- `msgBody`：JSON 文本，包含 `msg`（文字）、`msgType=0`。

历史来自 `/api/listen/together/multi/match/msg/history`。参数为 `roomId`、`direction=0`、`page`（JSON 文本，size 与可选 cursor）。官方初始与向前翻页都使用 direction=0。响应 `data.records` 与 `data.page`（more/cursor/size）。消息字段包含 sendUid/sendTime/nickname/avatarUrl/msgType/imChatRoomMsgBody；文字位于 imChatRoomMsgBody.text。官方按 sendUid + sendTime 去重；实现同样使用该组合，同时过滤不属于本房间或 onlyCanSeeUserIds 不包含当前账号的记录。

原始 App 输入限制：双人 20、多人 100；0.4.0 接入多人文字，后续的表情和附件见下方对应版本。407 表示服务端内容拒绝，405 表示发送频率限制。发送按用户操作触发，失败保留草稿，超时不会自动重发；服务侧只在进程内对相同 requestId 去重，不声称上游提供全局幂等保证。

房间聊天从历史接口定时取回消息。0.4.0 自动测试仅向本地模拟服务发送文本，跨端收发另需真实房间验收。

## 原生私信邀请卡片（0.5.1）

用户反馈手机分享后仅看到“我们一起听歌吧！分享你喜欢的歌给大家，一起玩转多人一起听～”。0.5.1 之前的解析器只支持直接暴露的 URL，未覆盖官方卡片的包装跳转。

静态证据：`CommonMessage.fromJson` 从 JSON 的 `nativeUrl` 读取跳转；`module.s0.a` 从该 URI 的查询参数读取 `url1`（原生目标）和 `url2`（网页后备），原生目标可用则优先执行。新版 `music.biz.chat.meta.ResCardMsg` 同样读取 `nativeUrl`，`MsgBody` 还可以把卡片装在 JSON 字符串 `body` 中。

独立实现递归解析这些编码目标和 WebView 的 `url`，仅保留严格验证过的官方多人分享路由或已核实的 multiListenTogether/joinRoom 深链，绝不执行 URI 或访问外层地址。兼容官方 HTTP 分享地址后规范为 HTTPS；拒绝非官方网站、双人、跟听、无有效房间参数和非法编码。对消息结构遍历、URL 解码层数与扫描量设上限。私信历史只额外检查消息 body/msgBody/nativeUrl，不扫描发送者昵称或头像等资料字段。

按官方模型构造的卡片通过回归，用户随后确认私信邀请验证通过。只有说明文字、没有可验证链接的消息无法据此识别出具体房间。[用户验证记录](VALIDATION.md)

## 私信已读（0.9.0）

官方体验包 `classes8.dex` 的 messagecenter.api.c.a(Long) 及 MessageCenterDetailFragment 调用确认：`/api/communication/msg/unread/count/clean` 接收 `userId`，用于清除指定会话未读。客户端只在当前会话可见、窗口获焦且最新历史加载成功时提交单个 UID；不发送空 userId 来清除全部会话。此接口经内置 API 的固定受限通用调用执行，前端不能指定 URI 或目标列表。响应失败不清除角标，支持重试。

## 完整待播列表（0.10.0）

原生客户端 b0.t0(roomId) 打开的组件为 `rn-tt-playlist`。通过官方 `rncache/resinfo/get`（moduleName=rn-tt-playlist，sdkVersion=0.60）取得公开 bundle 元数据：version=1677825891305，fullMd5=bd3635b6b23e79815ea33822af2ccff1。只做静态字段核实，不把下载物纳入产品。

该组件使用 `/api/listen/together/multi/match/wait/song/list`，参数 `roomId`、`page=JSON.stringify({size:20,cursor:""})`；下一页沿用 data.page.cursor 和 more。条目在 data.songLists，内含 songInfo.resourceId / bizId / title / artistName / coverUrl，以及 rcmdUid / nickname。首段可能包含当前播放条目，使用业务 ID 匹配后排除；不能用歌曲 ID 去掉所有重复歌曲。心跳 nextSongs 只是近期预览。

## 消息类型与表情（0.10.0）

LTMultiMatchRoomMsgInfo 定义 msgType=0 普通消息、1 互动、2 推歌、3 通用通知；普通消息附带 emoji 时为图片/表情。LTMultiEmojiInfo 提供 emojiId、emojiGroupId、emojiName、emojiImgUrl、width、height、format；LTMultiMsgBody 提供 text、mainStateText、msgRichText.contentTextList（text / highLighted / orpheus）。resourceInfo 包含资源 ID、标题、封面及歌手。

官方聊天发送器对图片/表情仍使用 msgType=0，把 EmojiItem 放入 clientExt.emoji，msgBody.msg 使用名称占位。0.10.0 发送时只选择已收到的表情，继续校验账号当前房间并解析真实 chatroomId，不接受前端指定聊天室。文字及媒体信息继续从诊断中脱敏。互动、推歌通知由对应官方行为产生，不伪造通知。

私信兼容原有 msg JSON 与新版 msgType/body：图片 1、资源卡片 2、语音 4、视频 5、音乐资源 30–48、文件 49；旧 msg.type 与新版 msgType 的值不混用。只有实际提供的 HTTPS 媒体地址可播放，应用不猜测缺失的媒体地址、不执行 HTML 或任意 orpheus 深链。

## 房间互动（0.11.0）

官方枚举 LTMultiSongOperateType：UP=2、LIKE=3，均携带 roomId/songId/bizId/checkToken。RN 队列组件的删除调用同一 song/operate，operate=7；结果检查 data.result 或 failedCode。队列的 selfRcmd、uped、liked 与 songInfo.upCnt/zanCnt 用于展示。点赞当前状态通过已核实的 multi/played/song/info（roomId/songBizId）读取。

删除前服务侧核对当前房间、登录 UID 和完整待播中的 rcmdUid，按 bizId + resourceId 匹配，不允许删除正在播放或其他人的推荐。点赞前检查当前播放业务条目，避免歌曲已切换时误赞旧条目。UP 是官方顶歌优先级操作，客户端不伪造固定排序。

## 附件上传与私信消息（0.11.0）

官方发送链：messagecenter.detail.d → communication/send/msg，参数 sendMsgBody 和 checkToken。RawMessage 包含 channelId、scene=1、receiverUserIds（本实现只给一个 UID）、msgBody 和空 refMsgBody/symphonyId。msgBody 内 msgType=1 图片、4 语音、5 视频，body 为 JSON 字符串，unikey 为客户端请求 UUID。

官方 PostImageHelper 上传图片后设置远端 URL；PicMsg 字段包括 url/name/width/height/format/size/md5/emojiId/emojiGroupId。PostVoiceHelper 使用 nos/token/whalealloc，type=audio，bucket=ymusic，bizKey=519abfd2，上传后设置 voiceKey 和 nosKey；VoiceMsg.duration 单位为秒。PostVideoHelper 使用 type=video、bucket=cloudmusic、bizKey=cb8c016e，写入 videoKey、nosKey 与 coverImage；duration 保持毫秒。

通用 NOS 分片使用固定官方 nosup-hz1.127.net 地址与 x-nos-token，offset/context/complete/version 参数；不跟随上传重定向。图片用 nos/token/alloc 的 yyimgs；普通文件用 dmusic 上传后通过既有单收件人 send_text 发送文件名和下载链接。原生 FILE=49 的完整上传/发送链未核实，因此不伪造该类型。

房间图片沿用 msgType=0 + clientExt.emoji 格式，emojiId/groupId=0 表示上传图片，保留 GIF 格式。账号或房间变化后禁止提交旧目标；预览阶段不上传，上传阶段可取消，提交阶段出现网络超时按结果未知处理。只支持当前 NOS 通道 1，其他通道明确报错；上传资源 ID 不接受已丢失精度的数字。接收时优先使用服务端确认的媒体地址，文件链接限定网易云资源域名。

## 官方自定义表情（0.12.0）

官方 BigExpressionFragment / module.bigexpression.d 使用 `/api/social/emoji/groups`，私信 resourceType=2，多人一起听 resourceType=3；返回 data.emojiGroups，分组字段 id/name/edit。以 edit=true 识别自定义分组，不硬编码分组 ID。分组明细 `/api/social/emoji/groups/detail/page` 使用 emojiGroupId、cursor 和 size=10，结果位于 data.emojis / data.page.more / data.page.cursor。

EmojiSubInfo 包含 emojiId、picId、emojiGroupId、emojiImgUrl、name/emojiName、width、height、format。没有显式图片 URL 时，官方 ImageUrlUtils 通过图片 ID 生成 music.126.net 地址。已验证 picId=109951166199016466 的哈希路径为 5rgzlgx3yofdin1Rnf8iQw==，与公开客户端内引用一致。内置请求针对表情及 NOS 接口使用 JSON token 原文保留大整数，避免先转 Number 再恢复导致精度丢失；这些请求仍通过 HTTPS/EAPI 加密请求发送。

上传流程沿用 NOS 图片上传，随后调用 `/api/social/emoji/upload`，imgs 是数组 JSON 字符串，单项含 picId/width/height/format。data.emojiMap 非空才确认保存，data.toast 用于官方限制提示。保存不调用任何房间或私信发送接口。私信发送复用已核实的 communication/send/msg 图片类型 1，保留 emojiId/groupId 和图片 URL；不重新上传收藏图片。

外部 Docker API 如果在返回前已经把大整数转成失真的 Number，客户端无法还原原始 ID；推荐使用安装包内置 API。

## 官方成员目录与成员推荐

`rn-tt-user` 页面不再只靠 status/IM 的成员子集：

- `/api/listen/together/multi/match/room/user/list`：按 `roomId` 返回完整 `multiLtRoomUserDTOList` 与 `totalUserNum`，成员含 `rcmdSongCount`、`likeCount`、`follow`、`leave`。
- `/api/listen/together/multi/match/room/user/info`：按 `roomId`、`userId`、`page=JSON.stringify({size:1000,cursor:""})` 返回该成员的 `multiLtRoomUserDTO` 和 `songInfoVo.songLists`。`status=0` 是待播，`status=1/2` 是已播；`rcmdSongCount`、`likeCount` 直接使用，不靠前端从队列累加。官方默认 `size=30`，实测 `size=1000` 可用：一个 `rcmdSongCount=7937` 的成员返回 7859 条，8 页且无重复。`size=7937` 或 `7999` 一次请求即可返回全部 7859 条（`more=false`，约 3.5 MB）；`size=8000` 返回空页，建议常规列表用 1000，一次性拿全时再用接近总数的 size。

成员抽屉先拉完整目录，再对选中的成员请求详情；status/IM 只负责在线状态和进出的实时刷新。旧的 played/wait/list 聚合保留为降级路径。

成员集合（status 轮询或 IM 进出推送）变化时会重新拉取 `room/user/list`，不再只跟随切歌刷新。列表优先显示官方 `rcmdSongCount`；只有目录不可用时才回退到旧 played/wait 聚合，回退失败的错误不会覆盖已经拿到的官方计数。

成员详情只在切换成员、本地操作或手动刷新时重置；播放版本变化时只合并最新一页，保留用户已经翻到的历史页。后续页失败时保留已加载内容并在列表末尾重试；返回重复或空游标时停止继续请求。官方接口仍把当前曲列为待播时，按业务 ID 合并到已播组，避免同时出现“正在播放”和“顶歌”。

`played/song/list` 使用 `sort=2`（`playEnd` 倒序）。切歌后只从最新页向旧页翻，直到遇到本地已知的顶部 `songBizId` 或 `more=false`；只有首次加载、成员集合变化或本地操作后才扫完整历史。这与 api-enhanced 文档 16.1 的增量同步约定一致：同一首歌可以播放多次，边界必须用 `bizId` 而不是 `songId`。
