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

## 模型服务

页面页头提供当前模型选择器和“模型服务”Sheet。桌面 Sheet 宽 860px，移动端全屏，列表和
向导内容只在 Sheet 内部滚动。

- 推荐来源为“Eta Token Plan”。它来自外部 Eta gateway，不是 Bili Eye 自建网关；模型、
  账号状态、配额和错误通过 Eta host 的 `llm` 资源实时同步。
- Codex/Grok 订阅登录由 Eta gateway 的 `llm.loginStart/loginPoll` 管理。Bili Eye 只
  透传 connector、设备码、登录状态和结果，不保存 Eta 上游账号 token。
- 其他来源覆盖 DeepSeek、Moonshot China、Moonshot International、OpenRouter、Kimi
  for Coding、GLM Coding Plan CN/Global、Google AI Studio、OpenCode Zen，以及自定义
  OpenAI-compatible；这些 API key 由 Bili Eye 独立加密保存，不与 Eta Token Plan 混用。
- 来源状态包括正常、限流、登录失效、错误、已停用、未连接和等待登录。
- 模型发现优先请求 `/models`，失败时允许手填模型 ID。连接测试只做最小目录请求。
- API key 使用 AES-256-GCM 加密后存入 SQLite，密钥文件位于隔离配置目录
  `operator/model-secrets.key`；API 只返回 `••••` 加末四位掩码。
- 会话和任务分别保存模型来源、模型 ID 与显示名；会话选择优先于全局默认模型。
- 未发现可用模型时，快捷操作页禁用发送并自动打开模型服务列表。
- 完整请求链路为：Bili Eye Operator → 受 token 保护的 Eta adapter/agentd → Eta host
  会话/model 层 → 注册为 `llm` 的 provider → CPA `/v1` → 订阅或上游 API。
- Bili Eye 不读取 `llm/config.yaml` 的动态 access key，也不读取 CPA 账号 token。该 key
  由 Eta host 随机生成并只用于本机 gateway 内部链路；复制到 Bili Eye 会绕过 Eta 的
  账号状态、配额、撤销和审计边界。
- 当前 Eta host 通用 wire 暴露 `llm.refresh/loginStart/loginPoll/loginSubmit/
  loginCancel/setEnabled/remove` 和 `llm` 状态快照；`model.stream` 是 agent peer
  handler，未列入通用 wire 操作。生成通过受 token 保护的 OpenAI-compatible adapter
  接入：设置 `BILI_EYE_OPERATOR_ETA_ADAPTER_URL` 与可选
  `BILI_EYE_OPERATOR_ETA_ADAPTER_TOKEN`，adapter 必须调用 Eta 的 model.stream/会话层。
- Eta host 不可达、CPA 未就绪或 adapter 未配置时，接口返回具体不可用原因，不伪造模型、
  登录或生成成功。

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
- [1280×800 工作台](./assets/operator-workbench-1280x800.png)
- [1500×900 工作台](./assets/operator-workbench-1500x900.png)
- [1280×800 @125% 工作台](./assets/operator-workbench-125-percent.png)
- [1440×900 模型服务](./assets/operator-model-services-1440x900.png)
- [Eta Gateway 状态与账号](./assets/operator-eta-gateway-detail.png)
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
