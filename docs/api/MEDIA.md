# 附件上传、消息媒体与自定义表情

[接口总览](README.md) · [字段字典](MODELS.md) · [错误与状态](ERRORS.md) · [请求与响应样例](examples.json)

附件分配、上传、发消息和保存自定义表情是不同操作。某一步成功只确认该步。提交前应确认账号和目标仍然一致。

| 目标 | 已有请求依据的路径 | 关键数据 |
| --- | --- | --- |
| 房间图片 | 图片分配 → NOS 分片 → [房间发送](MESSAGING.md#chat-send) | `emojiId="0"`、`emojiGroupId="0"`、URL、宽高、格式 |
| 私信图片 | 图片分配 → NOS 分片 → [媒体私信](#send-media) | `msgType=1`，图片地址及尺寸 |
| 私信语音、视频 | 音视频分配 → NOS 分片 → 媒体私信 | `msgType=4/5`，资源 ID、NOS 键和时长 |
| 私信普通文件 | 文件分配 → NOS 分片 → [私信文本](MESSAGING.md#send-text) | 文件名和可用下载地址，原生文件类型 49 的发送未验证 |
| 已有自定义表情 | [表情明细](#emoji-list) → 房间发送或媒体私信 | 使用已有表情身份及图片 URL，无需重复上传 |
| 收藏普通图片 | 图片分配 → NOS 分片 → [登记表情](#emoji-upload) | 已上传的图片 ID 与尺寸 |
| 收藏已有表情 | [按表情身份收藏](#emoji-collect) | `emojiId` 与 `emojiGroupId` |

## 上传授权与数据传输

<a id="upload-key"></a>

### 申请图片或普通文件上传凭据

`POST /api/nos/token/alloc` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `filename: string`、`type="other"`、`bucket: string`、`nos_product=0`、`ext: string`、`local=false`、`md5: string`、`fileSize: int` 字节。 |
| 响应 | `result: UploadGrant`，含 `bucket`、`objectKey` 或 `key`、`docId` 或 `resourceId`、`token`，可能给出 `channel`、`outerUrl` 或 `downloadUrl`。 |
| 约束 | 图片桶为 `yyimgs`，普通文件桶为 `dmusic`。授权与本次上传对象绑定。 |
| 异常 | 凭据缺失、资源 ID 已丢精度或通道不受支持时，不具备有效的上传上下文。 |
| 关联 | [传输 NOS 分片](#upload-part) · [将已上传的图片登记为表情](#emoji-upload) · [发送文本、邀请或文件链接](MESSAGING.md#send-text) |
| 样例键 | `upload-key` |

<a id="av-key"></a>

### 申请语音或视频上传凭据

`POST /api/nos/token/whalealloc` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `filename, type, bucket, bizKey, contentType, md5: string`，`fileSize: int` 为字节数。 |
| 响应 | `data: UploadGrant`。音视频用 `data`，普通图片和文件用 `result`。 |
| 约束 | 语音使用 `audio / ymusic / 519abfd2`，视频使用 `video / cloudmusic / cb8c016e`。视频封面单独申请图片上传。 |
| 异常 | 凭据不可用时不能继续上传或提交消息。 |
| 关联 | [传输 NOS 分片](#upload-part) · [发送私信媒体](#send-media) · [申请图片或普通文件上传凭据](#upload-key) |
| 样例键 | `av-key`、`video-key` |

<a id="upload-part"></a>

### 传输 NOS 分片

`POST https://nosup-hz1.127.net/{bucket}/{objectKey}` · 上传凭据 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | 路径 `bucket, objectKey: string`。查询 `offset: int` 字节、`complete: bool`、`version="1.0"`、`context?: string`。请求头 `x-nos-token`、`Content-Type`。请求体为分片字节。 |
| 响应 | `offset?: int` 为已确认的结束偏移，`context?: string` 为续传上下文，可能含 `code` 或 `errCode`。 |
| 约束 | 这里覆盖通道 1。对象键按路径参数编码，首段从 0 开始，末段置 `complete=true`。上传凭据只用于对应存储服务。 |
| 异常 | 检查 HTTP 状态、`errCode` 和确认偏移。最后一段成功不会自动发送消息。 |
| 关联 | [申请图片或普通文件上传凭据](#upload-key) · [申请语音或视频上传凭据](#av-key) · [向房间发送文字、图片或表情](MESSAGING.md#chat-send) · [发送私信媒体](#send-media) |
| 样例键 | `upload-part` |

<a id="send-media"></a>

### 发送私信媒体

`POST /api/communication/send/msg` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `checkToken: string`，`sendMsgBody: JSON<object>` 含收件人、消息及时间。不同类型的内层结构见本章末尾。 |
| 响应 | `data.msgBody.msgId: ID`、`data.msgBody.status?: int`，服务端可补充确认后的媒体信息。 |
| 约束 | 文件上传完成后再提交。发送已有表情可直接引用已有图片和表情身份。 |
| 异常 | 状态 `-2` 或 `-1` 表示未被接受。未取得消息 ID 时，先按对端和历史核对。 |
| 关联 | [读取与一个对端的私信](MESSAGING.md#history) · [传输 NOS 分片](#upload-part) · [分页读取表情](#emoji-list) |
| 样例键 | `send-media`、`send-sticker`、`send-voice`、`send-video` |

## 自定义表情

<a id="emoji-groups"></a>

### 查询表情分组

`POST /api/social/emoji/groups` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `resourceType: int` 为 `2` 私信或 `3` 房间。 |
| 响应 | `data.emojiGroups: Array<{id: ID, name: string, edit: bool}>`。 |
| 约束 | 自定义分组依据 `edit=true` 识别，分组 ID 可能为负。 |
| 异常 | 某场景分组不可用时，不能沿用另一场景的分组结果。 |
| 关联 | [分页读取表情](#emoji-list) |
| 样例键 | `emoji-groups` |

<a id="emoji-list"></a>

### 分页读取表情

`POST /api/social/emoji/groups/detail/page` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `emojiGroupId: ID`，`cursor: string` 首批为空串，`size: int` 样例取 `10`。 |
| 响应 | `data.emojis: Emoji[]`、`data.page: Page`。 |
| 约束 | 有的条目只有 `picId`，没有直接图片地址。使用官方返回或已验证的图片资源。 |
| 异常 | 受限、数据缺失和不存在是不同状态。 |
| 关联 | [查询表情分组](#emoji-groups) · [收藏已有表情](#emoji-collect) · [删除已有自定义表情](#emoji-remove) · [发送私信媒体](#send-media) |
| 样例键 | `emoji-list` |

<a id="emoji-collect"></a>

### 收藏已有表情

`POST /api/social/emoji/collect` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `emojiId: ID`、`emojiGroupId: ID` 使用原表情身份。 |
| 响应 | `code: int` 为 200 且 `data.result: bool` 为真。 |
| 约束 | 使用有效表情 ID。普通图片走上传登记。 |
| 异常 | 缺少肯定回执时重新查询分组，不能仅凭 HTTP 成功确认。 |
| 关联 | [分页读取表情](#emoji-list) · [将已上传的图片登记为表情](#emoji-upload) |
| 样例键 | `emoji-collect` |

<a id="emoji-upload"></a>

### 将已上传的图片登记为表情

`POST /api/social/emoji/upload` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `imgs: JSON<Array<{picId: ID, width: int, height: int, format: string}>>`。 |
| 响应 | `data.emojiMap: Emoji[]`，`data.toast?: string` 可能说明限制。 |
| 约束 | `picId` 使用已上传图片的资源 ID。登记和发信分别确认。 |
| 异常 | `emojiMap` 缺失或为空时无法确认已保存。 |
| 关联 | [申请图片或普通文件上传凭据](#upload-key) · [传输 NOS 分片](#upload-part) · [分页读取表情](#emoji-list) |
| 样例键 | `emoji-upload` |

<a id="emoji-remove"></a>

### 删除已有自定义表情

`POST /api/social/emoji/cancel` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `emojiIds: JSON<ID[]>`，字符串内部为精确的十进制数字数组。已有请求范围为 1–100 个 ID。 |
| 响应 | `code: int` 为 200 且 `data.result: bool` 为真。 |
| 约束 | 目标必须有正式表情 ID。长数字不能先转换为浮点数再编码。 |
| 异常 | 若只剩图片 ID 或 ID 丢失精度，不能确定删除目标。 |
| 关联 | [分页读取表情](#emoji-list) |
| 样例键 | `emoji-remove` |

## 私信媒体内容

`sendMsgBody` 解码后含 `scene=1`、`receiverUserIds`、`channelId`、`symphonyId=""`、`refMsgBody={}` 和 `msgBody`。这里的两个目标字段都使用同一个对端 UID。`msgBody` 含 `msgType`、`body`、`unikey`、`msgTime`、`status`、`sendStatus`、`sender.user.userId` 和 `text`。其中 `body` 再编码成 JSON 字符串。`unikey` 标识本次消息，和登录扫码键无关。

| 类型 | 解码后的 `body` | 样例键 |
| --- | --- | --- |
| 1 普通图片 | `url, width, height, name, size, md5, format, emojiId, emojiGroupId` | `send-media` |
| 1 已有表情 | `url, emojiId, emojiGroupId, width, height, format, name` | `send-sticker` |
| 4 语音 | `voiceKey, nosKey, voiceUrl, duration, localFile`，时长为秒 | `send-voice` |
| 5 视频 | `videoKey, nosKey, videoUrl, duration, size`，时长为毫秒。可带 `coverImage{nosKey,picIdStr,url,width,height}` | `send-video` |

当接收的聊天图片只有普通图片身份时，保存为表情需要取得允许使用的图片字节，再上传和登记。可识别 PNG、JPEG、GIF、WebP。图片标识、表情标识和媒体 URL 是三个独立字段。对于受限表情，读取 `enable`、`disabled` 和可选原因，不能凭 URL 推断拥有发送权限。
