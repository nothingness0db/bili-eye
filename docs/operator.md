# Bili Eye Operator

## 边界

Bili Eye Operator 是单 Agent 工作流，不包含多 Agent、群聊、war room 或远程 daemon。

- 模型只接收对话、任务规则和受限只读工具的结构化结果，返回业务计划。
- Cookie、SESSDATA、bili_jct、原始 HTTP、SQL、Shell 和文件系统能力不会进入模型上下文。
- B 站搜索、详情、播放地址、抽帧下载、收藏夹和写操作全部由 Rust 执行。
- 收藏写只接受明确选择的 `folder_id` 与逐条 `bvid`，不提供整夹删除接口。
- 写操作必须先完成候选预览，再经过独立审批和独立执行两个人工步骤。
- 所有写任务共用进程级串行锁，单批最多 5 条，批间继续受 B 站写预算约束。

## 限流与风控

| 操作 | 最小间隔 |
| --- | ---: |
| search | 800 ms |
| detail | 600 ms |
| frame | 1000 ms |
| favorite-read | 500 ms |
| favorite-write | 1000 ms |

操作预算与现有全局预算同时生效，并由 `BiliClient` 的所有 clone/snapshot 共享。HTTP
403/412、JSON `-403`、`-352` 或 `v_voucher` 会使客户端进入 10 分钟冷却；当前运行标记为
失败，后续请求直接拒绝，不会换凭据或重试。

## Eta sidecar

本机 Eta `0.5.1-rc.3` agentd 暴露 provider/session/ACP RPC，但没有可直接使用的 LLM chat
RPC。可复现检查为：

```text
node probe-wire.mjs sub llm
# snapshot.sections.models = []
node probe-wire.mjs call llm status '{}'
# error: unknown op: llm.status
```

完整 `ops` 列表包含 `providers.*`、`sessions.*`、`acp.*`，不含 `llm.chat`、
`llm.complete` 或 `llm.prompt`。因此适配层不复制 Eta UI，也不另起远程 daemon，而是：

1. 读取本机 `~/.eta/config.json` 的 provider、baseUrl、模型列表、headers 和 API key。
2. 只在 Rust 进程内选择兼容 Chat Completions 的模型。
3. 强制 sidecar URL 为 HTTPS 或 loopback HTTP。
4. 未发现 provider 时把 `available=false` 和原因返回前端，发送入口明确禁用。

可用环境变量覆盖：

```text
BILI_EYE_OPERATOR_PROVIDER
BILI_EYE_OPERATOR_MODEL
BILI_EYE_OPERATOR_SIDECAR_URL
BILI_EYE_OPERATOR_API_KEY
```

离线演示使用显式 `BILI_EYE_OPERATOR_DEMO=1`，provider 名为 `eta-fixture`。该模式不会访问
模型服务，收藏写只记录 `simulated` 状态。

## 持久化

迁移 `m20261208_000001_operator` 新增：

- `operator_conversation`、`operator_message`
- `operator_task`、`operator_run`、`operator_tool_call`
- `operator_approval`、`operator_candidate`、`operator_rule`
- `operator_favorite_change`、`operator_favorite_snapshot`
- `operator_usage`、`operator_artifact`

长对话保留原始消息和压缩摘要；历史搜索同时查标题与消息正文。收藏变更快照在执行删除前
写入 `operator_favorite_snapshot`。幂等键为
`folder_id:bvid:action`，数据库还有同列唯一索引。

## 只读数据工具

白名单工具：

- `sources`
- `videos`
- `dynamics`
- `comments`
- `upper_stats`
- `video_stats`
- `elec_stats`
- `task_board`

工具输入只接受时间范围、UP、关键词、对比和异常过滤等类型化字段。工具结果包含
`generatedAt`、`freshnessAt`、覆盖起止、行数、截断标记、聚合与警告。模型没有 SQL 入口。

## 演示

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/demo/start-demo.ps1 -Restart
```

演示种子覆盖 7 个投稿源、3 个收藏夹、24 个视频、4 条动态、评论、UP/视频/充电统计、
1 个 Operator 任务、2 个候选、审批和结果产物。数据只写入 `.demo-runtime/config/data.sqlite`。

关键界面：

- [桌面三栏](./assets/operator-workbench-desktop.png)
- [移动端对话](./assets/operator-workbench-mobile.png)
- [移动端结果 Sheet](./assets/operator-workbench-mobile-results.png)
- [全局快捷输入](./assets/operator-quick-input.png)

Playwright 在 1500×900 基准视口测得：

| CSS 视口 | document 高度 | viewport 高度 | `#main` client/scroll | 内部滚动区 |
| --- | ---: | ---: | ---: | ---: |
| 1280×800 | 800 | 800 | 720 / 720 | 4 |
| 1440×900 | 900 | 900 | 820 / 820 | 4 |
| 1500×900 | 900 | 900 | 820 / 820 | 4 |
| 1024×800（1280@125%） | 800 | 800 | 720 / 720 | 4 |
| 1152×900（1440@125%） | 900 | 900 | 820 / 820 | 4 |
| 1200×900（1500@125%） | 900 | 900 | 820 / 820 | 4 |

四个内部滚动区为任务列表、长对话列表、聊天流和结果栏；外层 `#main` 固定为
`overflow:hidden`。52rem 以下任务和结果切换为 Sheet，主视图只保留对话与录入区。

## 迁移与回滚

升级：

```powershell
cargo +stable-x86_64-pc-windows-gnu build -p bili_sync
```

首次启动会自动向前迁移。手动数据库回滚只回退本次迁移：

```sql
DROP INDEX IF EXISTS idx_operator_artifact_task;
DROP INDEX IF EXISTS idx_operator_favorite_snapshot_task;
DROP INDEX IF EXISTS idx_operator_favorite_change_task;
DROP INDEX IF EXISTS idx_operator_favorite_change_idempotent;
DROP INDEX IF EXISTS idx_operator_rule_task;
DROP INDEX IF EXISTS idx_operator_candidate_task;
DROP INDEX IF EXISTS idx_operator_approval_status;
DROP INDEX IF EXISTS idx_operator_tool_call_run;
DROP INDEX IF EXISTS idx_operator_run_task;
DROP INDEX IF EXISTS idx_operator_task_status;
DROP INDEX IF EXISTS idx_operator_message_content;
DROP INDEX IF EXISTS idx_operator_message_conversation;
DROP INDEX IF EXISTS idx_operator_conversation_updated;
DROP TABLE IF EXISTS operator_artifact;
DROP TABLE IF EXISTS operator_usage;
DROP TABLE IF EXISTS operator_favorite_snapshot;
DROP TABLE IF EXISTS operator_favorite_change;
DROP TABLE IF EXISTS operator_rule;
DROP TABLE IF EXISTS operator_candidate;
DROP TABLE IF EXISTS operator_approval;
DROP TABLE IF EXISTS operator_tool_call;
DROP TABLE IF EXISTS operator_run;
DROP TABLE IF EXISTS operator_task;
DROP TABLE IF EXISTS operator_message;
DROP TABLE IF EXISTS operator_conversation;
```

现有业务表不做破坏性变更；回滚本次迁移不会删除视频、动态、评论和统计数据。
