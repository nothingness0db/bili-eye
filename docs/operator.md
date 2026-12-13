# Bili Eye Operator

## 边界

Bili Eye Operator 是单 Agent 工作流，不包含多 Agent、群聊、war room 或远程 daemon。

- 模型接收对话、任务规则和受限只读结果，返回搜索请求、回答或操作计划。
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

## 模型连接

在快捷操作中添加兼容 Chat Completions 的服务。仅允许 HTTPS 或本机回环 HTTP。

未选择数据库中的模型时，后端也支持以下环境变量：

```text
BILI_EYE_OPERATOR_PROVIDER
BILI_EYE_OPERATOR_MODEL
BILI_EYE_OPERATOR_SIDECAR_URL
BILI_EYE_OPERATOR_API_KEY
```

离线演示使用显式 `BILI_EYE_OPERATOR_DEMO=1`，provider 名为 `offline-fixture`。该模式不会访问
模型服务，收藏写只记录 `simulated` 状态。

## 模型服务

页面页头提供当前模型选择器和“模型服务”Sheet。桌面 Sheet 宽 860px，移动端全屏，列表和
向导内容只在 Sheet 内部滚动。

- 支持的来源包括 DeepSeek、Moonshot China、Moonshot International、OpenRouter、Kimi
  for Coding、GLM Coding Plan CN/Global、Google AI Studio、OpenCode Zen，以及自定义
  OpenAI-compatible。
- 来源状态包括正常、限流、密钥无效、错误和已停用。
- 模型发现优先请求 `/models`，失败时允许手填模型 ID。连接测试只做最小目录请求。
- API key 使用 AES-256-GCM 加密后存入 SQLite，密钥文件位于隔离配置目录
  `operator/model-secrets.key`；API 只返回 `••••` 加末四位掩码。
- 会话和任务分别保存模型来源、模型 ID 与显示名；会话选择优先于全局默认模型。
- 未发现可用模型时，快捷操作页禁用发送并自动打开模型服务列表。

## 持久化

迁移 `m20261208_000001_operator` 新增：

- `operator_conversation`、`operator_message`
- `operator_task`、`operator_run`、`operator_tool_call`
- `operator_approval`、`operator_candidate`、`operator_rule`
- `operator_favorite_change`、`operator_favorite_snapshot`
- `operator_usage`、`operator_artifact`

压缩不删除原始消息。最近六条保留原文，更早消息生成摘录并记录压缩边界；后续请求使用
这份摘要和边界之后的对话。历史搜索同时查标题与消息正文。用量汇总每轮模型调用，缺少
价格信息时显示费用未知，而非免费。

审批冻结本次预览、目标收藏夹、操作、演示模式及勾选项的 ID、BV 号和 aid。重新规划或
预览会撤销旧审批。迁移 `m20261214_000001_operator_approval_scope` 使旧版待审批和
已批准的授权失效，升级后请重新预览。执行前核对原审批和目标夹成员，无法完整核对（含
超过 2,000 条）时不写入。删除前的快照写入 `operator_favorite_snapshot`。
幂等键为 `approval_id:folder_id:bvid:action`，同一审批重试会跳过成功项，并先核对
结果不明确的条目；另一次独立审批不受之前同一视频同一动作的限制。

## 搜索和来源

模型可通过 `search` 指定公开关键词、账号或视频类型和页码。每条消息最多三轮，每轮一次搜索，
每次请求 10 条。重复查询会停止，搜索失败直接结束当前运行。演示模式仅查询本地夹具。

模型可读取标题、简介、标签、作者 UID、发布日期和封面地址。封面图片仅在界面展示。
每条回答保留本轮视频（BV 号）和账号（UID）来源；发起收藏计划时可在原回答中勾选视频，
后端核对会话、消息及所选 BV 号。账号命中不计作视频，不能直接作为收藏候选。
检索命中不代表已确认视频内容或人物观点。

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

工具只接受各自支持的类型化字段；未知字段、非法范围或不支持的过滤条件会报错，不会退化为全库查询。工具结果包含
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
- [1280×800 工作台](./assets/operator-workbench-1280x800.png)
- [1500×900 工作台](./assets/operator-workbench-1500x900.png)
- [1280×800 @125% 工作台](./assets/operator-workbench-125-percent.png)
- [1440×900 模型服务](./assets/operator-model-services-1440x900.png)
- [模型服务暗色](./assets/operator-model-services-dark.png)
- [添加来源第 1 步](./assets/operator-model-add-step-1.png)
- [添加来源第 2 步](./assets/operator-model-add-step-2.png)
- [添加来源第 3 步](./assets/operator-model-add-step-3.png)
- [来源详情与密钥掩码](./assets/operator-model-detail.png)
- [移动端模型服务](./assets/operator-model-services-mobile.png)

Playwright 在 1500×900 基准视口测得：

| CSS 视口 | document 高度 | viewport 高度 | `#main` client/scroll | 内部滚动区 |
| --- | ---: | ---: | ---: | ---: |
| 1280×800 | 800 | 800 | 720 / 720 | 4 |
| 1440×900 | 900 | 900 | 820 / 820 | 4 |
| 1500×900 | 900 | 900 | 820 / 820 | 4 |
| 1024×640（1280×800 @125%） | 640 | 640 | 560 / 560 | 4 |
| 1152×720（1440×900 @125%） | 720 | 720 | 640 / 640 | 4 |
| 1200×720（1500×900 @125%） | 720 | 720 | 640 / 640 | 4 |

四个内部滚动区为任务列表、长对话列表、聊天流和结果栏；外层 `#main` 固定为
`overflow:hidden`。52rem 以下任务和结果切换为 Sheet，主视图只保留对话与录入区。
模型服务的桌面与移动 Sheet 同样不增加外层文档高度，列表和向导由 Sheet 内部滚动。
模型服务 Sheet 在 1440×900 下实测宽 860px，移动端为 390×844 全屏；
1280×800、1440×900 与移动端打开 Sheet 后 document 高度仍分别等于 viewport。

## 迁移与回滚

升级：

```powershell
cargo +stable-x86_64-pc-windows-gnu build -p bili_sync
```

首次启动会自动向前迁移。若同时回滚模型服务扩展，先执行文末的
`m20261208_000002_model_services` 回滚，再执行下面的 Operator 基础回滚。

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

模型服务扩展迁移 `m20261208_000002_model_services` 应先于上一段单独回滚：

```sql
DROP INDEX IF EXISTS idx_operator_model_default;
DROP INDEX IF EXISTS idx_operator_model_source_model;
DROP INDEX IF EXISTS idx_operator_model_source_status;
DROP TABLE IF EXISTS operator_model;
DROP TABLE IF EXISTS operator_model_source;
ALTER TABLE operator_task DROP COLUMN model_name;
ALTER TABLE operator_task DROP COLUMN model_id;
ALTER TABLE operator_task DROP COLUMN model_source_id;
ALTER TABLE operator_conversation DROP COLUMN model_name;
ALTER TABLE operator_conversation DROP COLUMN model_id;
ALTER TABLE operator_conversation DROP COLUMN model_source_id;
```

现有业务表不做破坏性变更；回滚本次迁移不会删除视频、动态、评论和统计数据。
