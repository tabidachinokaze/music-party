# 歌单、专辑、歌手与个人收藏

[接口总览](README.md) · [字段字典](MODELS.md) · [错误与状态](ERRORS.md) · [请求与响应样例](examples.json)

个人收藏、歌单收录和房间互动是独立关系。一首歌可以属于多个歌单，被当前账号标记为喜欢，并在一个房间内有多条推荐记录。

| 关系 | 关联键 | 读取依据 |
| --- | --- | --- |
| 歌单曲序 | 歌单 ID 和位置 | `playlist.trackIds[].id` |
| 专辑曲序 | 专辑 ID 和位置 | `songs[].id` |
| 歌手与曲目 | 音乐人 ID | `songs[]`，按指定顺序分页 |
| 个人喜欢 | 账号 UID 和歌曲 ID | `ids[]` |
| 房间推荐 | 房间 ID 和推荐 ID | [房间队列](MULTIPLAYER.md#queue) |

## 接口

<a id="playlists"></a>

### 查询用户歌单

`POST /api/user/playlist` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `uid: ID` 为用户，`limit: int`、`offset: int` 分页，`includeVideo: bool` 为附加选项。 |
| 响应 | `playlist: Playlist[]`，`more?: bool`。包括自建和收藏的歌单。 |
| 约束 | `creator.userId` 表示创建者。创建者为本人且 `specialType=5` 是本人喜欢歌单。 |
| 异常 | 空集合和会话失效分开判断。 |
| 关联 | [查询当前账号](AUTH.md#account) · [读取歌单及完整曲序](#playlist) · [读取个人喜欢的歌曲 ID](#likes) |
| 样例键 | `playlists` |

<a id="playlist"></a>

### 读取歌单及完整曲序

`POST /api/v6/playlist/detail` · 按权限 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `id: ID` 为歌单，`n: int`、`s: int` 为请求数量参数。 |
| 响应 | `playlist: Playlist`，`trackIds?: Array<{id: ID}>`，`tracks?: Song[]`。 |
| 约束 | 按 `trackIds` 排序，缺少歌曲详情时用歌曲接口分批查询。 |
| 异常 | 没有 `trackIds` 时无法确定完整曲序或断定某曲不在其中。 |
| 关联 | [查询用户歌单](#playlists) · [批量查询歌曲](MUSIC.md#songs) · [添加歌曲到歌单](#playlist-add) |
| 样例键 | `playlist` |

<a id="playlist-add"></a>

### 添加歌曲到歌单

`POST /api/playlist/manipulate/tracks` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `op: string` 取 `add`，`pid: ID` 为歌单，`trackIds: JSON<ID[]>` 为歌曲 ID 集合，`imme: string` 取 `"true"`。 |
| 响应 | `code: int`。检查可选的 `data` 及 `data.result: bool`，任一明确为 `false` 表示未确认成功。 |
| 约束 | 核对登录 UID、歌单创建者和曲目是否已存在。此处覆盖本人创建的普通歌单，喜欢歌单走个人收藏接口。 |
| 异常 | 发生权限不足、目标变化或提交超时时，重新查询歌单再判断结果。 |
| 关联 | [查询当前账号](AUTH.md#account) · [读取歌单及完整曲序](#playlist) · [添加或取消个人喜欢](#like) |
| 样例键 | `playlist-add` |

<a id="albums"></a>

### 查询收藏专辑

`POST /api/album/sublist` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `limit: int`、`offset: int` 为数量和偏移，`total: bool` 指定是否取总数。 |
| 响应 | `data: Album[]`，`count?: int`，`hasMore?: bool` 或 `more?: bool`。 |
| 约束 | 收藏目录按当前账号取数。专辑下的歌曲来自专辑详情。 |
| 异常 | 分页标记缺失时，不能把首批记录数直接当作总数。 |
| 关联 | [查询当前账号](AUTH.md#account) · [查询专辑及曲目](#album) |
| 样例键 | `albums` |

<a id="album"></a>

### 查询专辑及曲目

`POST /api/v1/album/{id}` · 按权限 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | 路径 `id: ID` 为专辑 ID，无其他业务参数。 |
| 响应 | `album: Album`，`songs: Song[]` 按专辑曲序排列。 |
| 约束 | 从 `al.id`、`album.id` 或合法专辑资源取得 ID。 |
| 异常 | 专辑元数据不代表每首歌曲均有可用音源。 |
| 关联 | [查询收藏专辑](#albums) · [批量查询歌曲](MUSIC.md#songs) · [获取音源授权结果](MUSIC.md#audio) |
| 样例键 | `album` |

<a id="artist-songs"></a>

### 查询歌手曲目

`POST /api/v1/artist/songs` · 按权限 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `id: ID` 为歌手。`order: string` 取 `hot` 或 `time`，`offset, limit: int`。另有 `private_cloud: string`、`work_type: int`。 |
| 响应 | `songs: Song[]`，`total?: int`，`more?: bool`。 |
| 约束 | 署名可能缺少 ID。同名音乐人不能按名称直接合并。 |
| 异常 | 缺 ID 时可按名称搜索后再核对实体。 |
| 关联 | [按关键词搜索](MUSIC.md#search) · [批量查询歌曲](MUSIC.md#songs) |
| 样例键 | `artist-songs` |

<a id="likes"></a>

### 读取个人喜欢的歌曲 ID

`POST /api/song/like/get` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `uid: ID` 为账号 ID。 |
| 响应 | `ids: ID[]`，标识喜欢的歌曲集合。 |
| 约束 | 集合可以判断成员关系，具体曲序需查询对应喜欢歌单。 |
| 异常 | 取数失败时收藏关系未知，不能将全部歌曲判为未收藏。 |
| 关联 | [查询当前账号](AUTH.md#account) · [查询用户歌单](#playlists) · [添加或取消个人喜欢](#like) |
| 样例键 | `likes` |

<a id="like"></a>

### 添加或取消个人喜欢

`POST /api/radio/like` · 登录 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `trackId: ID`，`like: bool` 表示新增或取消。`alg: string`、`time: string` 为调用参数。 |
| 响应 | `code: int`，成功后可通过喜欢列表复核。 |
| 约束 | 该操作改变个人账号与曲目的关系。房间收藏动态另有操作码 5，房间点赞为操作码 3。 |
| 异常 | 提交结果未知时按账号重新读取喜欢列表。 |
| 关联 | [读取个人喜欢的歌曲 ID](#likes) · [对推荐执行操作](MULTIPLAYER.md#room-operate) |
| 样例键 | `like` |
