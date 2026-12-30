# 错误、业务状态与不确定结果

[接口总览](README.md) · [字段字典](MODELS.md) · [异常样例](examples.json)

一次调用有三层结果。先确认传输是否完成，再检查响应中的业务码，最后核对该操作所需的确认字段及目标身份。例如，建房可能收到 HTTP 成功响应和 `code=200`，但 `data.success=false` 仍表示建房失败。

## 常见返回值

| 字段或条件 | 业务含义 | 后续依据 |
| --- | --- | --- |
| `code=200` | 常见业务成功码，部分接口仍需额外确认 | 查看下方确认表 |
| `code=302` | 未登录或会话已失效，已有匿名房间查询样本 | [当前账号](AUTH.md#account) |
| `code=800` | 扫码键过期 | [新扫码键](AUTH.md#qr-key) |
| `code=801` | 等待扫码 | 同一键的后续状态 |
| `code=802` | 已扫码，等待授权 | 同一键的后续状态 |
| `code=803` | 扫码授权成功 | 有效会话和当前用户 UID |
| 房间发言 `405` | 发言过频 | 避免立即重复提交 |
| 房间发言 `407` | 内容未被接受 | 按业务拒绝处理，不能按超时重试 |
| 心跳 `488` | 房间已失效 | [房间状态](MULTIPLAYER.md#room-status)，旧快照不再有效 |
| `data.failedType=MULTI_SONG_NOT_SATISFIED` | 初始歌曲不符合建房条件，曾在 `songId=0` 时观察到 | 核对有效歌曲 ID 及服务端许可 |
| `data.roomStatus=EXPIRED` | 邀请不可用 | 获取有效邀请，不能由过期邀请推断当前账号是否仍在房间 |
| `data.msgBody.status=-2` 或 `-1` | 媒体消息未被接受 | 核对发送结果和会话历史 |

表内数字按各接口的业务字段解释，HTTP 状态码另行记录。`data.failedCode` 是歌曲操作自己的结果码。遇到未知状态应保留原始值和已有的 `failedMessage`、`failedMsg`、`message` 或 `msg`，不能将未知值默认为成功。

## 写入确认条件

| 操作 | 需要确认 | 缺少确认时核对 |
| --- | --- | --- |
| [建房](MULTIPLAYER.md#create)、[提交匹配](MULTIPLAYER.md#match)、[离房](MULTIPLAYER.md#leave) | `data.success=true` | 当前房间关系，匹配另等实际通知 |
| [确认加入](MULTIPLAYER.md#join) | `data.success=true` 且快照的 `roomId` 等于目标 | 当前房间快照 |
| [歌曲操作](MULTIPLAYER.md#room-operate) | 按操作码组合判断 `data.failedCode` 和 `data.result` | 当前推荐 ID、待播记录、心跳或点赞状态 |
| [添加到歌单](LIBRARY.md#playlist-add) | `code=200` 且 `data`、`data.result` 均未明确为假 | 歌单曲目 ID 序列 |
| [私信已读](MESSAGING.md#read) | `code=200` 且 `data` 未明确为假 | 对端未读数和最新历史 |
| [收藏](MEDIA.md#emoji-collect)、[删除表情](MEDIA.md#emoji-remove) | `code=200` 且 `data.result=true` | 指定分组及表情 ID |
| [登记表情](MEDIA.md#emoji-upload) | `data.emojiMap` 有可识别条目 | `data.toast` 和自定义表情集合 |
| [媒体私信](MEDIA.md#send-media) | 有 `data.msgBody.msgId` 且状态未拒绝 | 对端历史中服务端确认的消息 |
| [文本私信](MESSAGING.md#send-text)、[房间聊天](MESSAGING.md#chat-send) | 已取得成功回执且无明确拒绝，仍要区分提交与实际送达 | 相应的私信或房间历史 |

## 哪些情况不能直接重发

- 请求尚未发出和提交后失去响应的含义不同。发送、推荐、点赞或创建房间后发生超时，可能已经改变服务端状态。先读取对应状态，再判断是否还需要提交。
- 已收到上传成功回执，只能确认文件传输。没有消息回执时不能推断发信成功，也不能直接断定失败。
- `more=true` 但游标为空或重复时，分页进度无法确认。先前取得的记录仍然有效，尚不能据此推断剩余条目为零。
- 语义上的未知值包括联系人在线状态缺失、尚无成员资料、缺少互动计数和没有完整时间线。参见[字段字典](MODELS.md)。

[异常样例](examples.json)中的 `failures` 将服务端明确拒绝、传输无回执和异常分页分别记录。`transport` 和 `phase` 用于说明模拟条件，不属于网易云返回字段。
