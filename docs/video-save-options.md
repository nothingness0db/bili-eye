# 视频源保存内容

收藏夹、合集/列表、用户投稿和稍后再看均支持九项独立保存开关。旧数据没有
`save_options` 字段时按全部开启处理；前端只提交类型化的 `saveOptions`，后端按 JSON
持久化到各来源表。

| 开关 | 产物或字段 | 对应状态 |
| --- | --- | --- |
| 视频文件 | `.mp4` | 分页状态 1 |
| 封面 | `-poster.jpg`、`-fanart.jpg`、分页缩略图 | 视频状态 0、分页状态 0 |
| 标题 | NFO `<title>` | 视频状态 1、分页状态 2 |
| 简介 | NFO `<plot>` | 视频状态 1、分页状态 2 |
| 视频数据快照 | `metadata.json` | 视频状态 5 |
| UP 主头像 | `folder.jpg` | 视频状态 2 |
| UP 主信息 | `person.nfo` | 视频状态 3 |
| 弹幕 | `.zh-CN.default.ass` | 分页状态 3 |
| 字幕 | `.zh-CN.srt` | 分页状态 4 |

关闭开关不会删除已有文件。重新开启时只清除对应子任务的成功位和总完成位，下一轮下载
仅补齐受影响产物。视频状态从五段扩展为六段，新增第 6 段只管理数据快照；迁移会让
历史视频仅重新执行快照任务，不重跑已有视频、NFO、UP 主和分页任务。

全局 `skip_option` 仍然生效。例如全局关闭弹幕时，即使来源开启弹幕也不会请求弹幕接口。

## 离线验收

下载行为使用 loopback HTTP 夹具和真实下载管线，不访问 B 站：

```powershell
cargo +stable-x86_64-pc-windows-gnu test -p bili_sync save_options_nine_item_local_fixture_acceptance -- --ignored --nocapture
```

九项均执行“关闭不生成、重新开启补齐、关闭不删除已有文件、仅开启单项不串产物、状态
保持完成”五类断言：

| 项目 | 关闭 | 重新开启 | 保留已有文件 | 单项隔离 | 状态不卡死 |
| --- | --- | --- | --- | --- | --- |
| 视频文件 | 通过 | 通过 | 通过 | 通过 | 通过 |
| 封面 | 通过 | 通过 | 通过 | 通过 | 通过 |
| 标题 | 通过 | 通过 | 通过 | 通过 | 通过 |
| 简介 | 通过 | 通过 | 通过 | 通过 | 通过 |
| 视频数据快照 | 通过 | 通过 | 通过 | 通过 | 通过 |
| UP 主头像 | 通过 | 通过 | 通过 | 通过 | 通过 |
| UP 主信息 | 通过 | 通过 | 通过 | 通过 | 通过 |
| 弹幕 | 通过 | 通过 | 通过 | 通过 | 通过 |
| 字幕 | 通过 | 通过 | 通过 | 通过 | 通过 |

## 页面验收

隔离 demo 通过 `scripts/demo/start-demo.ps1` 启动，使用独立 SQLite、demo 数据和关闭
外网代理的后端。浏览器脚本覆盖四类来源编辑、刷新、后端重启后持久化，以及视频源页和
Operator 页的桌面/移动布局：

```powershell
cd web
$env:BILI_EYE_DEMO_URL = "http://127.0.0.1:5174"
node scripts/verify-save-options.mjs configure
# 重启 demo 后端和前端后
node scripts/verify-save-options.mjs verify
```

截图：

- `docs/assets/video-source-save-options-1440x900.png`
- `docs/assets/video-source-save-options-1280x800.png`
- `docs/assets/video-source-save-options-mobile.png`
- `docs/assets/video-sources-1440x900.png`
- `docs/assets/video-sources-1280x800.png`
- `docs/assets/video-sources-mobile.png`
- `docs/assets/operator-save-options-1440x900.png`
- `docs/assets/operator-save-options-1280x800.png`
- `docs/assets/operator-save-options-mobile.png`

实测四个视口的 `documentWidth`/`bodyWidth` 均等于视口宽度；Operator 在 1440x900、
1280x800、390x844 下文档高度也等于视口高度。浏览器 console error 和 page error
均为 0。
