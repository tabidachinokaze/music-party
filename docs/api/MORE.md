# 补充接口

正文各分册之外、程序也在用的接口。路径都是业务 URI，“weapi”表示要用网页加密，其余用默认加密。

## 人和收藏

| 内容 | 接口 | 说明 |
| --- | --- | --- |
| 资料 | `/api/v1/user/detail/{uid}` | weapi。`peopleCanSeeMyPlayRecord` 表示能不能看听歌排行 |
| 公开的歌单 | `/api/user/playlist` | `specialType=5` 且属于本人的是“喜欢的音乐”，对方可能没公开 |
| 关注的人 | `/api/user/getfollows/{uid}` | 按 `offset` 翻页 |
| 粉丝 | `/api/user/getfolloweds/{uid}` | `offset` 不起作用，每页固定 30 人，翻页要在 `lasttime` 里给上一页最后一位的 `time` |
| 关注、取消 | `/api/user/follow/{uid}`、`/api/user/delfollow/{uid}` | 取消会清掉关注天数 |
| 听歌排行 | `/api/v1/play/record` | weapi。`type` 1 是一周，0 是全部。看别人的时次数都是 0；没公开时提示无权限 |
| 收藏的歌手 | `/api/artist/sublist` | weapi |
| 收藏状态 | 歌单 `subscribed`、歌手 `followed`、专辑 `/api/album/detail/dynamic` 的 `isSub` | |
| 收藏、取消 | `/api/playlist/subscribe`、`/api/artist/sub`、`/api/album/sub` 和对应的 `un` 接口 | |

`/api/song/like/get` 不能用来看别人喜欢的音乐：不管传谁的编号，返回的都是当前账号自己的。

## 歌手

| 内容 | 接口 | 说明 |
| --- | --- | --- |
| 资料和热门 50 首 | `/api/v1/artist/{id}` | `accountId` 是歌手自己的账号，没有入驻就没有 |
| 全部歌曲 | `/api/v1/artist/songs` | `order` 为 `hot` 或 `time`，每页 100。和热门 50 首的排序不完全一样，接上时要去重 |
| 专辑 | `/api/artist/albums/{id}` | weapi，每页 30，看 `more` |
| 相似歌手 | `/api/discovery/simiArtist` | weapi，参数名是 `artistid` |
| 粉丝数、关注多久 | `/api/artist/follow/count/get` | weapi，`fansCnt`、`followDay`、`followDayCnt` |
| 长介绍 | `/api/artist/introduction` | weapi，`introduction[]` 的 `ti`、`txt` |

## 搜索和评论

- `/api/cloudsearch/pc` 的 `type`：1002 是用户，1006 是歌词。按歌词搜时 `more` 一直是 `false`，翻页要看总数。
- 评论用 `/api/v2/resource/comments`，带回复数，可以展开楼中楼。

## 云盘上传

1. `/api/cloud/upload/check` 查重。
2. `/api/nos/token/alloc` 领凭据。
3. 向 `nosup-jd1.127.net` 传文件。服务器上已有同一个文件时跳过。查询接口给的地址不加密，同一台服务器也支持 HTTPS。
4. `/api/upload/cloud/info/v2` 登记。
5. `/api/cloud/pub/v2` 发布。在这之前云盘里没有变化。

`/api/cloud/del` 用的是云盘编号，对上曲库的歌和歌曲编号可能不同。

## 聊天和私信

- 私信的图片、表情和语音走 `/api/communication/send/msg`。
- 读私信记录要用较新的安卓客户端标识。用电脑版标识时，语音会整条漏掉；旧安卓版会换成“版本过低”的提示。
- 语音记录里只有 `nosKey`（桶/对象），地址由它拼出。语音发出后常常没有回执，要到记录里核对。
- 会话列表里的 `followed` 总是假的，关系看 `mutual` 和 `authStatus`。列表不说最后一条是谁发的。
- 房间里的图片表情，正文固定是“（升级App到最新版本即可查看该消息）”，换新的客户端标识也一样；图在同一条的 `emoji` 里，`emojiName` 常常是空的。
- 图片和表情的缩略图只有一帧，动图要取原图。

## 聊天室推送

连接方式见[实时事件](EVENTS.md)。进房后用到的消息：

| 编号 | 内容 |
| --- | --- |
| `30000` | 完整的播放进度：歌曲、位置、版本。切歌、推歌时推送，平时约每 30 秒重发 |
| `30005` | 在线人数 |

## 单位不统一的地方

听歌足迹里，累计和每年的时长是秒，每天和一段时间的合计是分钟。

## 外部链接

- 电脑上的邀请网页打开 `orpheus://` 加 Base64 的 JSON：`cmd=listentogether`、`roomId`、`inviterId`。
- 歌曲页的“打开客户端”也是这种写法：`cmd=play`、`type=song`、`id`。网页上放不了的歌单、专辑会带着 `type=playlist`、`album` 转过来。
- 手机上的邀请是 `orpheus://nm/multiListenTogether/joinRoom`。
