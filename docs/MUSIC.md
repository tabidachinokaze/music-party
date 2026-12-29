# 搜索、歌曲、音源与歌词

[接口总览](README.md) · [字段字典](MODELS.md) · [错误与状态](ERRORS.md) · [请求与响应样例](examples.json)

歌曲 ID 可来自搜索、歌单、专辑、推荐及消息资源。用同一个曲库 ID 分别查询元数据、播放授权和歌词，三者的可用性相互独立。批量歌曲详情按 ID 关联，不能假设与请求数量和顺序一致。

## 接口

<a id="search"></a>

### 按关键词搜索

`POST /api/cloudsearch/pc` · 按权限 · 歌手搜索匿名实测

| 项目 | 说明 |
| --- | --- |
| 请求 | `s: string` 为关键词，`type: int` 取 `1` 歌曲、`100` 歌手、`1000` 歌单。`limit: int`、`offset: int` 控制分页，`total: bool` 请求总数。 |
| 响应 | `result: object` 按类型含 `songs[]/songCount`、`artists[]/artistCount` 或 `playlists[]/playlistCount`。计数为整数。 |
| 约束 | 首批偏移为 0。搜索类型决定应读取的集合。 |
| 异常 | 区分空结果、计数缺失和非成功业务码。 |
| 关联 | [批量查询歌曲](#songs) · [查询歌手曲目](LIBRARY.md#artist-songs) · [读取歌单及完整曲序](LIBRARY.md#playlist) |
| 样例键 | `search`、`search-artists`、`search-playlists` |

<a id="songs"></a>

### 批量查询歌曲

`POST /api/v3/song/detail` · 按权限 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `c: JSON<Array<{id: ID}>>`，编码前为歌曲 ID 对象数组。该字段内 ID 用精确十进制数字。 |
| 响应 | `songs: Song[]`，字段含 `id`、`name`、`ar[]`、`al`、`dt`。 |
| 约束 | 按 `id` 回填集合。已核对的请求范围为每批最多 500 个 ID，服务端硬上限待核。 |
| 异常 | 响应中缺少某个 ID 时，该曲的详情仍然未知。 |
| 关联 | [按关键词搜索](#search) · [读取歌单及完整曲序](LIBRARY.md#playlist) · [获取音源授权结果](#audio) · [获取歌词与译文](#lyrics) |
| 样例键 | `songs` |

<a id="audio"></a>

### 获取音源授权结果

`POST /api/song/enhance/player/url/v1` · 按权限 · 匿名播放有样本

| 项目 | 说明 |
| --- | --- |
| 请求 | `ids: JSON<ID[]>`，`level: string` 样例为 `standard`，`encodeType: string` 样例为 `flac`。 |
| 响应 | `data: object[]`，逐项读取 `id: ID`、`url: string 或 null`、`freeTrialInfo?: object 或 null`。 |
| 约束 | 返回结果受账号和曲目权限约束。请求规格不能保证实际返回的格式或可听范围。 |
| 异常 | 空 URL 或试听限制见本章末尾。 |
| 关联 | [批量查询歌曲](#songs) · [按码率查询音源](#audio-legacy) |
| 样例键 | `audio`、`audio-unavailable` |

<a id="audio-legacy"></a>

### 按码率查询音源

`POST /api/song/enhance/player/url` · 按权限 · 请求核对

| 项目 | 说明 |
| --- | --- |
| 请求 | `ids: JSON<ID[]>`，`br: int` 为请求码率，单位 bit/s。 |
| 响应 | `data: object[]`，按 `id` 匹配 `url` 与 `freeTrialInfo`，字段含义同音源授权结果。 |
| 约束 | 兼容接口使用码率参数。两条路径均遵守相同的账号授权范围。 |
| 异常 | 播放权限不足时仍以服务端返回为准。 |
| 关联 | [获取音源授权结果](#audio) |
| 样例键 | `audio-legacy` |

<a id="lyrics"></a>

### 获取歌词与译文

`POST /api/song/lyric` · 按权限 · 匿名实测

| 项目 | 说明 |
| --- | --- |
| 请求 | `id: ID` 为歌曲 ID。`tv, lv, rv, kv: int` 示例均取 `-1`，`_nmclfl: int` 取 `1`。 |
| 响应 | `lrc.lyric?: string` 原词，`tlyric.lyric?: string` 译词，`nolyric?: bool`。 |
| 约束 | LRC 的分钟、秒及小数换算为毫秒，再应用对应文件的 `offset`。同一行可含多个时间标签。按时间戳关联译文。 |
| 异常 | 区分明确无歌词、缺少原词和仅缺译文。 |
| 关联 | [批量查询歌曲](#songs) |
| 样例键 | `lyrics` |

<a id="lyrics-v1"></a>

### 获取逐字歌词

`POST /api/song/lyric/v1` · 按权限 · 登录实测（2026-12-30）

| 项目 | 说明 |
| --- | --- |
| 请求 | `id: ID` 为歌曲 ID，`cp: bool` 取 `false`，`tv, lv, rv, kv, yv, ytv, yrv: int` 均取 `0`。走 eapi。 |
| 响应 | 除 `lrc`、`tlyric` 外，`yrc.lyric?: string` 为逐字原词，`ytlrc.lyric?: string` 为按逐字时间给的译词（LRC 格式）。 |
| 约束 | 逐字原词每行为 `[行开始,行时长](字开始,字时长,0)字…`，单位毫秒，字的时间从整首开头算起。作词、作曲等是单独的 JSON 行 `{"t":毫秒,"c":[{"tx":"文字"}]}`。歌词文字本身可能带括号。 |
| 异常 | 很多歌没有 `yrc`，这时用同一次响应里的 `lrc`。 |
| 关联 | [获取歌词与译文](#lyrics) |

<a id="roam"></a>

### 私人漫游

`POST /api/v1/radio/get` · 需登录 · 登录实测（2026-12-30）

| 项目 | 说明 |
| --- | --- |
| 请求 | 无参数，走 weapi。 |
| 响应 | `data: Song[]`，每次 3 首，字段为旧格式 `artists[]`、`album`、`duration`。 |
| 约束 | 每次请求给出新的几首，没有分页，需自行按 ID 去重。 |
| 异常 | 空数组表示这次没有取到，稍后再试。 |
| 关联 | [告诉网易云不喜欢](#roam-dislike) |

<a id="roam-dislike"></a>

### 告诉网易云不喜欢

`POST /api/radio/trash/add` · 需登录 · 登录实测（2026-12-30，一次）

| 项目 | 说明 |
| --- | --- |
| 请求 | `songId: ID`，`alg: string` 取 `RT`，`time: int` 为听到第几秒。走 weapi。 |
| 约束 | 会写入账号，影响以后的推荐。 |
| 关联 | [私人漫游](#roam) |

<a id="report"></a>

### 上报听歌

`POST https://clientlog.music.163.com/eapi/feedback/weblog` · 需登录 · 登录实测（2026-12-30）

| 项目 | 说明 |
| --- | --- |
| 请求 | `logs: JSON<object[]>`，每条含 `action` 和 `json`。`startplay` 带歌曲 `id`、`type: song`；`play` 另带 `time`（听了几秒）和 `end`（`playend` 放完，`interrupt` 中途换掉）。加密前路径为 `/api/feedback/weblog`。登录信息里的 `os` 要改成 `osx`；用 `pc` 时返回成功但没有计入。 |
| 约束 | 会写入账号。据 ncm-api-rs 说明，`startplay` 进最近播放，`play` 涨听歌排行。 |
| 异常 | 返回 200 只说明收到，不等于已计入。结果不明时不要重发，会重复计数。 |

## 数据缺失的含义

| 条件 | 含义 |
| --- | --- |
| 搜索结果有 ID，详情批次中缺项 | 该批次没有此条元数据，原集合中的位置仍然存在 |
| `url` 为空 | 本次没有可用音源，歌曲资料仍然有效 |
| `freeTrialInfo` 有效 | 只具有响应所表明的试听权限 |
| `nolyric=true` | 服务端明确标记无歌词 |
| 缺少 `lrc.lyric` 且未给出 `nolyric=true` | 本次没有取得原词，不能推断为纯音乐 |
| 仅缺 `tlyric.lyric` | 没有取得译文，原词仍可使用 |
