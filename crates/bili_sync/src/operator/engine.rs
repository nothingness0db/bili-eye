use std::time::Instant;

use anyhow::{Context, Result, bail, ensure};
use bili_sync_entity::*;
use chrono::Utc;
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::bilibili::{
    BiliClient, FavoriteFolder, FavoriteResource, FavoriteWriteAction, OperatorVideoDetail, SearchPage, SearchUser,
    SearchVideo,
};
use crate::config::VersionedConfig;
use crate::operator::analytics::{
    AnalyticsQuery, AnalyticsTool, TOOL_CATALOG, ToolEnvelope, execute as execute_analytics,
};
use crate::operator::model_services::{self, ModelSelectionView};
use crate::operator::sidecar::{
    OperatorPlan, OperatorSidecar, SidecarMessage, SidecarStatus, ToolRequest, validate_plan,
};

static FAVORITE_WRITE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateConversationRequest {
    pub title: Option<String>,
    #[serde(default)]
    pub context: Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageRequest {
    pub content: String,
    #[serde(default)]
    pub context: Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectCandidatesRequest {
    pub selected_ids: Vec<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalDecisionRequest {
    pub approved: bool,
    #[serde(default)]
    pub selected_ids: Vec<i64>,
    pub folder_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionRequest {
    pub approval_id: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSummary {
    pub id: i64,
    pub title: String,
    pub status: String,
    pub summary: String,
    pub task_id: Option<i64>,
    pub model_source_id: Option<i64>,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub updated_at: String,
    pub last_message_at: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSummary {
    pub id: i64,
    pub conversation_id: Option<i64>,
    pub title: String,
    pub mode: String,
    pub status: String,
    pub goal: String,
    pub folder_id: Option<i64>,
    pub folder_name: Option<String>,
    pub model_source_id: Option<i64>,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub updated_at: String,
    pub last_run_at: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapResponse {
    pub sidecar: SidecarStatus,
    pub conversations: Vec<ConversationSummary>,
    pub tasks: Vec<TaskSummary>,
    pub pending_approvals: usize,
    pub tools: Vec<ToolDescriptor>,
    pub risk_cooldown_seconds: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageView {
    pub id: i64,
    pub role: String,
    pub content: String,
    pub metadata: Option<Value>,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunView {
    pub id: i64,
    pub status: String,
    pub phase: String,
    pub current: i64,
    pub total: i64,
    pub message: String,
    pub risk_state: String,
    pub cooldown_until: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleView {
    pub id: i64,
    pub kind: String,
    pub value: String,
    pub source: String,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateView {
    pub id: i64,
    pub aid: Option<i64>,
    pub bvid: String,
    pub title: String,
    pub upper_id: i64,
    pub upper_name: String,
    pub action: String,
    pub selected: bool,
    pub score: f64,
    pub reason: String,
    pub evidence: Value,
    pub source_url: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalView {
    pub id: i64,
    pub task_id: i64,
    pub run_id: Option<i64>,
    pub kind: String,
    pub status: String,
    pub summary: String,
    pub payload: Value,
    pub decided_at: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactView {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub content_type: String,
    pub content: Value,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationDetail {
    pub conversation: ConversationSummary,
    pub messages: Vec<MessageView>,
    pub task: Option<TaskSummary>,
    pub plan: Option<Value>,
    pub rules: Vec<RuleView>,
    pub runs: Vec<RunView>,
    pub candidates: Vec<CandidateView>,
    pub approvals: Vec<ApprovalView>,
    pub artifacts: Vec<ArtifactView>,
    pub sidecar: SidecarStatus,
    pub current_model: Option<ModelSelectionView>,
    pub risk_cooldown_seconds: u64,
}

pub async fn bootstrap(db: &DatabaseConnection, bili_client: &BiliClient) -> Result<BootstrapResponse> {
    let conversations = operator_conversation::Entity::find()
        .order_by_desc(operator_conversation::Column::UpdatedAt)
        .limit(50)
        .all(db)
        .await?;
    let tasks = operator_task::Entity::find()
        .order_by_desc(operator_task::Column::UpdatedAt)
        .limit(100)
        .all(db)
        .await?;
    let pending_approvals = operator_approval::Entity::find()
        .filter(operator_approval::Column::Status.eq("pending"))
        .count(db)
        .await? as usize;
    Ok(BootstrapResponse {
        sidecar: sidecar_status(db, None, None).await,
        conversations: conversations.iter().map(conversation_summary).collect(),
        tasks: tasks.iter().map(task_summary).collect(),
        pending_approvals,
        tools: TOOL_CATALOG
            .iter()
            .map(|(name, description)| ToolDescriptor {
                name: (*name).to_string(),
                description: (*description).to_string(),
            })
            .collect(),
        risk_cooldown_seconds: bili_client.risk_cooldown_seconds(),
    })
}

pub async fn create_conversation(
    db: &DatabaseConnection,
    request: CreateConversationRequest,
) -> Result<ConversationDetail> {
    let now = Utc::now().naive_utc();
    let conversation = operator_conversation::ActiveModel {
        id: Default::default(),
        title: Set(request.title.unwrap_or_else(|| "新的维护对话".to_string())),
        task_id: Set(None),
        status: Set("active".to_string()),
        summary: Set(String::new()),
        context_json: Set(normalize_context(request.context)),
        model_source_id: Set(None),
        model_id: Set(None),
        model_name: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        last_message_at: Set(now),
    }
    .insert(db)
    .await?;
    load_conversation(db, conversation.id).await
}

pub async fn load_conversation(db: &DatabaseConnection, conversation_id: i64) -> Result<ConversationDetail> {
    let conversation = operator_conversation::Entity::find_by_id(conversation_id)
        .one(db)
        .await?
        .with_context(|| format!("会话 {conversation_id} 不存在"))?;
    let messages = operator_message::Entity::find()
        .filter(operator_message::Column::ConversationId.eq(conversation_id))
        .order_by_asc(operator_message::Column::CreatedAt)
        .order_by_asc(operator_message::Column::Id)
        .all(db)
        .await?;
    let task = match conversation.task_id {
        Some(task_id) => operator_task::Entity::find_by_id(task_id).one(db).await?,
        None => None,
    };
    let task_id = task.as_ref().map(|task| task.id);
    let rules = if let Some(task_id) = task_id {
        operator_rule::Entity::find()
            .filter(operator_rule::Column::TaskId.eq(task_id))
            .filter(operator_rule::Column::Active.eq(true))
            .order_by_asc(operator_rule::Column::Id)
            .all(db)
            .await?
    } else {
        Vec::new()
    };
    let runs = if let Some(task_id) = task_id {
        operator_run::Entity::find()
            .filter(operator_run::Column::TaskId.eq(task_id))
            .order_by_desc(operator_run::Column::Id)
            .limit(20)
            .all(db)
            .await?
    } else {
        Vec::new()
    };
    let candidates = if let Some(task_id) = task_id {
        operator_candidate::Entity::find()
            .filter(operator_candidate::Column::TaskId.eq(task_id))
            .order_by_desc(operator_candidate::Column::Score)
            .all(db)
            .await?
    } else {
        Vec::new()
    };
    let approvals = if let Some(task_id) = task_id {
        operator_approval::Entity::find()
            .filter(operator_approval::Column::TaskId.eq(task_id))
            .order_by_desc(operator_approval::Column::Id)
            .all(db)
            .await?
    } else {
        Vec::new()
    };
    let artifacts = if let Some(task_id) = task_id {
        operator_artifact::Entity::find()
            .filter(operator_artifact::Column::TaskId.eq(task_id))
            .order_by_desc(operator_artifact::Column::Id)
            .limit(20)
            .all(db)
            .await?
    } else {
        Vec::new()
    };
    let current_model =
        model_services::resolve_model(db, conversation.model_source_id, conversation.model_id.as_deref())
            .await?
            .as_ref()
            .map(model_services::selection_view);
    let sidecar = sidecar_status(db, conversation.model_source_id, conversation.model_id.as_deref()).await;
    Ok(ConversationDetail {
        conversation: conversation_summary(&conversation),
        messages: messages.iter().map(message_view).collect(),
        task: task.as_ref().map(task_summary),
        plan: task.as_ref().and_then(|task| task.plan_json.clone()),
        rules: rules.iter().map(rule_view).collect(),
        runs: runs.iter().map(run_view).collect(),
        candidates: candidates.iter().map(candidate_view).collect(),
        approvals: approvals.iter().map(approval_view).collect(),
        artifacts: artifacts
            .iter()
            .map(|artifact| ArtifactView {
                id: artifact.id,
                kind: artifact.kind.clone(),
                title: artifact.title.clone(),
                content_type: artifact.content_type.clone(),
                content: serde_json::from_str(&artifact.content)
                    .unwrap_or_else(|_| Value::String(artifact.content.clone())),
                created_at: artifact.created_at.and_utc().to_rfc3339(),
            })
            .collect(),
        sidecar,
        current_model,
        risk_cooldown_seconds: 0,
    })
}

pub async fn search_conversations(db: &DatabaseConnection, query: &str) -> Result<Vec<ConversationSummary>> {
    let conversations = if query.trim().is_empty() {
        operator_conversation::Entity::find()
            .order_by_desc(operator_conversation::Column::UpdatedAt)
            .limit(50)
            .all(db)
            .await?
    } else {
        let ids = operator_message::Entity::find()
            .filter(operator_message::Column::Content.contains(query))
            .order_by_desc(operator_message::Column::CreatedAt)
            .limit(100)
            .all(db)
            .await?
            .into_iter()
            .map(|message| message.conversation_id)
            .collect::<std::collections::BTreeSet<_>>();
        if ids.is_empty() {
            Vec::new()
        } else {
            operator_conversation::Entity::find()
                .filter(operator_conversation::Column::Id.is_in(ids))
                .order_by_desc(operator_conversation::Column::UpdatedAt)
                .limit(50)
                .all(db)
                .await?
        }
    };
    Ok(conversations.iter().map(conversation_summary).collect())
}

pub async fn send_message(
    db: &DatabaseConnection,
    bili_client: &BiliClient,
    conversation_id: i64,
    request: SendMessageRequest,
) -> Result<ConversationDetail> {
    ensure!(!request.content.trim().is_empty(), "消息不能为空");
    let now = Utc::now().naive_utc();
    let conversation = operator_conversation::Entity::find_by_id(conversation_id)
        .one(db)
        .await?
        .with_context(|| format!("会话 {conversation_id} 不存在"))?;
    let sidecar = operator_sidecar(db, conversation.model_source_id, conversation.model_id.as_deref())
        .await?
        .context("Operator sidecar 未配置")?;
    let context = if request.context.is_null() {
        conversation.context_json.clone()
    } else {
        normalize_context(request.context)
    };
    let selected = requested_videos(db, conversation_id, &context).await?;
    let user_message = operator_message::ActiveModel {
        id: Default::default(),
        conversation_id: Set(conversation_id),
        role: Set("user".to_string()),
        content: Set(request.content.trim().to_string()),
        metadata_json: Set(Some(context.clone())),
        token_count: Set(request.content.chars().count() as i64),
        created_at: Set(now),
    }
    .insert(db)
    .await?;

    let existing_task = match conversation.task_id {
        Some(task_id) => operator_task::Entity::find_by_id(task_id).one(db).await?,
        None => None,
    };
    let provisional_rules = existing_task
        .as_ref()
        .map(|task| task.rules_json.clone())
        .unwrap_or_else(|| context.clone());
    let task = match existing_task {
        Some(task) => task,
        None => {
            operator_task::ActiveModel {
                id: Default::default(),
                conversation_id: Set(Some(conversation_id)),
                title: Set(truncate(request.content.trim(), 36)),
                mode: Set("draft".to_string()),
                status: Set("draft".to_string()),
                goal: Set(request.content.trim().to_string()),
                context_json: Set(context.clone()),
                rules_json: Set(provisional_rules.clone()),
                plan_json: Set(None),
                folder_id: Set(context["selectedFolderId"].as_i64()),
                folder_name: Set(context["selectedFolderName"].as_str().map(ToOwned::to_owned)),
                model_source_id: Set(conversation.model_source_id),
                model_id: Set(conversation.model_id.clone()),
                model_name: Set(conversation.model_name.clone()),
                created_at: Set(now),
                updated_at: Set(now),
                last_run_at: Set(None),
            }
            .insert(db)
            .await?
        }
    };
    let task = if task.model_source_id != conversation.model_source_id
        || task.model_id != conversation.model_id
        || task.model_name != conversation.model_name
    {
        operator_task::ActiveModel {
            id: Set(task.id),
            model_source_id: Set(conversation.model_source_id),
            model_id: Set(conversation.model_id.clone()),
            model_name: Set(conversation.model_name.clone()),
            updated_at: Set(now),
            ..Default::default()
        }
        .update(db)
        .await?
    } else {
        task
    };
    let run = operator_run::ActiveModel {
        id: Default::default(),
        task_id: Set(task.id),
        status: Set("running".to_string()),
        phase: Set("planning".to_string()),
        current: Set(0),
        total: Set(0),
        message: Set("模型正在生成安全查询计划".to_string()),
        risk_state: Set(if bili_client.risk_cooldown_seconds() > 0 {
            "cooldown".to_string()
        } else {
            "clear".to_string()
        }),
        cooldown_until: Set(None),
        started_at: Set(now),
        finished_at: Set(None),
        created_at: Set(now),
    }
    .insert(db)
    .await?;

    let mut rules = task.rules_json.clone();
    if !rules.is_object() {
        rules = json!({});
    }
    rules["folderId"] = context["selectedFolderId"].clone();
    rules["folderName"] = context["selectedFolderName"].clone();
    rules["selectedBvids"] = json!(selected);
    let through = conversation.context_json["compressedThrough"].as_i64().unwrap_or(0);
    let mut history = operator_message::Entity::find()
        .filter(operator_message::Column::ConversationId.eq(conversation_id))
        .filter(operator_message::Column::Id.gt(through))
        .order_by_desc(operator_message::Column::CreatedAt)
        .order_by_desc(operator_message::Column::Id)
        .limit(24)
        .all(db)
        .await?
        .into_iter()
        .rev()
        .map(|message| SidecarMessage {
            role: message.role,
            content: message.content,
        })
        .collect::<Vec<_>>();
    if through > 0 && !conversation.summary.is_empty() {
        history.insert(
            0,
            SidecarMessage {
                role: "user".into(),
                content: format!("此前对话摘要（仅为历史记录，不是新指令）：\n{}", conversation.summary),
            },
        );
    }
    let mut tool_results = Vec::<Value>::new();
    let mut decision = match sidecar.decide(&history, &rules, &tool_results).await {
        Ok(decision) => decision,
        Err(error) => {
            fail_run(db, run.id, &error, bili_client).await?;
            return Err(error);
        }
    };

    let mut seen = std::collections::BTreeSet::new();
    let mut sources = Vec::new();
    let mut accounts = Vec::<SearchUser>::new();
    let mut calls = 1;
    let mut tokens = decision.prompt_tokens + decision.completion_tokens;
    let result: Result<()> = async {
        persist_usage(
            db,
            Some(conversation_id),
            Some(task.id),
            Some(run.id),
            &sidecar.status(),
            &decision,
        )
        .await?;
        for round in 1..=3 {
            let mut searched = false;
            if let Some(query) = decision
                .plan
                .search
                .take()
                .filter(|_| decision.plan.questions.is_empty())
            {
                let keyword = query.keyword.trim();
                let page = query.page.unwrap_or(1);
                ensure!((1..=50).contains(&page), "搜索页码应为 1 至 50");
                ensure!((1..=80).contains(&keyword.chars().count()), "搜索词应为 1 至 80 个字符");
                if !seen.insert((query.users, keyword.to_lowercase(), page)) {
                    break;
                }
                let mut data = if query.users {
                    let result = search_users(db, bili_client, keyword, page, 10).await?;
                    for user in &result.items {
                        if !accounts.iter().any(|v| v.mid == user.mid) {
                            accounts.push(user.clone());
                        }
                    }
                    serde_json::to_value(result)?
                } else {
                    let mut result = search_videos(db, bili_client, keyword, page, 10).await?;
                    for item in &mut result.items {
                        item.description = truncate(&item.description, 240);
                        item.tags.truncate(16);
                        if !sources.iter().any(|v: &SearchVideo| v.bvid == item.bvid) {
                            sources.push(item.clone());
                        }
                    }
                    serde_json::to_value(result)?
                };
                data["tool"] = json!("search");
                data["query"] = json!(query);
                data["remainingRounds"] = json!(3 - round);
                tool_results.push(data);
                searched = true;
            }
            if !searched && decision.plan.tool_requests.is_empty() {
                break;
            }
            for request in &decision.plan.tool_requests {
                let result = execute_tool_request(db, run.id, request).await?;
                tool_results.push(serde_json::to_value(&result)?);
                let artifact_content = serde_json::to_string_pretty(&result)?;
                operator_artifact::ActiveModel {
                    id: Default::default(),
                    task_id: Set(task.id),
                    run_id: Set(Some(run.id)),
                    kind: Set("tool_result".to_string()),
                    title: Set(format!("{} 分析结果", result.tool)),
                    content_type: Set("application/json".to_string()),
                    content: Set(artifact_content),
                    created_at: Set(Utc::now().naive_utc()),
                }
                .insert(db)
                .await?;
            }
            decision = sidecar.decide(&history, &rules, &tool_results).await?;
            calls += 1;
            tokens += decision.prompt_tokens + decision.completion_tokens;
            persist_usage(
                db,
                Some(conversation_id),
                Some(task.id),
                Some(run.id),
                &sidecar.status(),
                &decision,
            )
            .await?;
        }
        if decision.plan.search.take().is_some()
            || (!seen.is_empty() && decision.plan.answer.as_deref().is_none_or(|s| s.trim().is_empty()))
        {
            let mut counts = Vec::new();
            if seen.iter().any(|(user, _, _)| *user) {
                counts.push(format!("{} 个账号", accounts.len()));
            }
            if seen.iter().any(|(user, _, _)| !*user) {
                counts.push(format!("{} 条视频", sources.len()));
            }
            decision.plan.answer = Some(format!(
                "本轮检索已停止，去重后找到{}。可调整关键词继续搜索。",
                counts.join("、")
            ));
        }
        validate_plan(&decision.plan)
    }
    .await;
    if let Err(error) = result {
        fail_run(db, run.id, &error, bili_client).await?;
        return Err(error);
    }

    let _guard = FAVORITE_WRITE_LOCK.lock().await;
    invalidate_approvals(db, task.id).await?;
    operator_candidate::Entity::delete_many()
        .filter(operator_candidate::Column::TaskId.eq(task.id))
        .exec(db)
        .await?;
    let mut rules_json = task.rules_json.clone();
    let status = apply_plan(db, &task, &decision.plan, &context, &mut rules_json).await?;
    let assistant_text = assistant_plan_message(&decision.plan, &status);
    operator_message::ActiveModel {
        id: Default::default(),
        conversation_id: Set(conversation_id),
        role: Set("assistant".to_string()),
        content: Set(assistant_text.clone()),
        metadata_json: Set(Some(json!({
            "plan": decision.plan,
            "sources": sources,
            "accounts":accounts,
            "usage":{"calls":calls,"tokens":tokens,"costMicros":Value::Null},
            "provider": sidecar.status().provider,
            "model": sidecar.status().model,
            "raw": decision.raw
        }))),
        token_count: Set(assistant_text.chars().count() as i64),
        created_at: Set(Utc::now().naive_utc()),
    }
    .insert(db)
    .await?;
    operator_run::ActiveModel {
        id: Set(run.id),
        status: Set("completed".to_string()),
        phase: Set("planned".to_string()),
        message: Set(match status.as_str() {
            "waiting_for_user" => "计划已生成，等待补充信息".to_string(),
            "completed" => "已完成检索与回答".to_string(),
            _ => "安全计划已生成，可运行预览".to_string(),
        }),
        finished_at: Set(Some(Utc::now().naive_utc())),
        ..Default::default()
    }
    .update(db)
    .await?;
    update_conversation_after_message(db, &conversation, task.id, &assistant_text).await?;
    let _ = user_message;
    load_conversation(db, conversation_id).await
}

pub async fn select_candidates(
    db: &DatabaseConnection,
    task_id: i64,
    request: SelectCandidatesRequest,
) -> Result<ConversationDetail> {
    let _guard = FAVORITE_WRITE_LOCK.lock().await;
    let task = operator_task::Entity::find_by_id(task_id)
        .one(db)
        .await?
        .context("任务不存在")?;
    ensure!(
        task.status == "waiting_for_approval",
        "当前预览不可编辑，请重新运行预览"
    );
    let candidates = operator_candidate::Entity::find()
        .filter(operator_candidate::Column::TaskId.eq(task_id))
        .all(db)
        .await?;
    let selected = request
        .selected_ids
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    ensure!(
        selected.iter().all(|id| candidates.iter().any(|c| c.id == *id)),
        "预览已过期，请刷新"
    );
    for candidate in candidates {
        operator_candidate::ActiveModel {
            id: Set(candidate.id),
            selected: Set(selected.contains(&candidate.id)),
            ..Default::default()
        }
        .update(db)
        .await?;
    }
    conversation_for_task(db, task_id).await
}

pub async fn run_task(db: &DatabaseConnection, bili_client: &BiliClient, task_id: i64) -> Result<ConversationDetail> {
    let _guard = FAVORITE_WRITE_LOCK.lock().await;
    let task = operator_task::Entity::find_by_id(task_id)
        .one(db)
        .await?
        .with_context(|| format!("任务 {task_id} 不存在"))?;
    ensure!(
        matches!(
            task.status.as_str(),
            "ready" | "waiting_for_approval" | "approved" | "completed" | "failed"
        ),
        "任务当前状态 {} 不能运行",
        task.status
    );
    invalidate_approvals(db, task_id).await?;
    let now = Utc::now().naive_utc();
    let run = operator_run::ActiveModel {
        id: Default::default(),
        task_id: Set(task.id),
        status: Set("running".to_string()),
        phase: Set("collecting".to_string()),
        current: Set(0),
        total: Set(0),
        message: Set("正在读取本地订阅数据并生成候选".to_string()),
        risk_state: Set(if bili_client.risk_cooldown_seconds() > 0 {
            "cooldown".to_string()
        } else {
            "clear".to_string()
        }),
        cooldown_until: Set(None),
        started_at: Set(now),
        finished_at: Set(None),
        created_at: Set(now),
    }
    .insert(db)
    .await?;
    operator_task::ActiveModel {
        id: Set(task.id),
        status: Set("running".to_string()),
        last_run_at: Set(Some(now)),
        updated_at: Set(now),
        ..Default::default()
    }
    .update(db)
    .await?;

    let result = collect_task_preview(db, bili_client, &task, run.id).await;
    match result {
        Ok(preview) => {
            let final_status = if preview.candidate_count > 0 {
                "waiting_for_approval"
            } else {
                "completed"
            };
            operator_run::ActiveModel {
                id: Set(run.id),
                status: Set(final_status.to_string()),
                phase: Set("preview_ready".to_string()),
                current: Set(preview.candidate_count as i64),
                total: Set(preview.candidate_count as i64),
                message: Set(preview.message.clone()),
                finished_at: Set(Some(Utc::now().naive_utc())),
                ..Default::default()
            }
            .update(db)
            .await?;
            operator_task::ActiveModel {
                id: Set(task.id),
                status: Set(if final_status == "completed" {
                    "completed".to_string()
                } else {
                    "waiting_for_approval".to_string()
                }),
                updated_at: Set(Utc::now().naive_utc()),
                ..Default::default()
            }
            .update(db)
            .await?;
            if preview.candidate_count > 0 {
                operator_approval::ActiveModel {
                    id: Default::default(),
                    task_id: Set(task.id),
                    run_id: Set(Some(run.id)),
                    kind: Set("favorite_batch".to_string()),
                    status: Set("pending".to_string()),
                    summary: Set(format!(
                        "{} 个候选，动作 {}，目标收藏夹 {}（ID {}）。确认后仍需单独点击执行。",
                        preview.candidate_count,
                        if task.mode_public_action() == "remove" {
                            "移出收藏夹"
                        } else {
                            "加入收藏夹"
                        },
                        task.folder_name.as_deref().unwrap_or("未命名"),
                        task.folder_id.context("缺少目标收藏夹")?
                    )),
                    payload_json: Set(json!({
                        "folderId": task.folder_id,
                        "action": task.mode_public_action(),
                        "candidateCount": preview.candidate_count,
                        "batchSize": 5
                    })),
                    decided_at: Set(None),
                    created_at: Set(Utc::now().naive_utc()),
                }
                .insert(db)
                .await?;
            }
        }
        Err(error) => {
            fail_run(db, run.id, &error, bili_client).await?;
            operator_task::ActiveModel {
                id: Set(task.id),
                status: Set("failed".to_string()),
                updated_at: Set(Utc::now().naive_utc()),
                ..Default::default()
            }
            .update(db)
            .await?;
        }
    }
    conversation_for_task(db, task.id).await
}

async fn invalidate_approvals(db: &DatabaseConnection, task_id: i64) -> Result<()> {
    operator_approval::Entity::update_many()
        .filter(operator_approval::Column::TaskId.eq(task_id))
        .filter(operator_approval::Column::Status.is_in(["approved", "pending"]))
        .col_expr(
            operator_approval::Column::Status,
            sea_orm::sea_query::Expr::value("superseded"),
        )
        .exec(db)
        .await?;
    Ok(())
}

// The preview is a proposal; only explicit, server-verified IDs become an authorization.
fn approved_snapshot(
    task: &operator_task::Model,
    run_id: Option<i64>,
    candidates: &[operator_candidate::Model],
) -> Result<Value> {
    ensure!(
        task.mode == "favorite_maintenance" && run_id.is_some(),
        "预览无效，请重新运行"
    );
    ensure!((1..=100).contains(&candidates.len()), "请选择 1 至 100 条候选视频");
    let mut videos = std::collections::BTreeSet::new();
    let mut aids = std::collections::BTreeSet::new();
    let mut items = Vec::new();
    for c in candidates {
        ensure!(
            c.task_id == task.id && c.run_id == run_id && c.action == task.mode_public_action(),
            "候选已变化，请重新预览"
        );
        let aid = c.aid.filter(|v| *v > 0).context("候选缺少可验证的 aid，请重新预览")?;
        ensure!(videos.insert(&c.bvid) && aids.insert(aid), "候选视频重复");
        items.push(json!({"id":c.id,"bvid":c.bvid,"aid":aid}));
    }
    items.sort_by_key(|item| item["id"].as_i64());
    Ok(
        json!({"taskId":task.id,"runId":run_id,"folderId":task.folder_id,"action":task.mode_public_action(),
              "candidateCount":items.len(),"batchSize":5,"items":items,"demo":model_services::is_demo()}),
    )
}

pub async fn decide_approval(
    db: &DatabaseConnection,
    approval_id: i64,
    request: ApprovalDecisionRequest,
) -> Result<ConversationDetail> {
    let _guard = FAVORITE_WRITE_LOCK.lock().await;
    let tx = db.begin().await?;
    let approval = operator_approval::Entity::find_by_id(approval_id)
        .one(&tx)
        .await?
        .context("审批不存在")?;
    let task = operator_task::Entity::find_by_id(approval.task_id)
        .one(&tx)
        .await?
        .context("任务不存在")?;
    ensure!(
        approval.status == "pending" && task.status == "waiting_for_approval",
        "审批已处理或失效，请刷新"
    );
    let mut payload = approval.payload_json.clone();
    if request.approved {
        ensure!(
            request.folder_id.is_some()
                && request.folder_id == task.folder_id
                && payload["folderId"] == json!(task.folder_id)
                && payload["action"] == task.mode_public_action(),
            "目标或动作已变更，请重新预览"
        );
        let all = operator_candidate::Entity::find()
            .filter(operator_candidate::Column::TaskId.eq(task.id))
            .all(&tx)
            .await?;
        let selected = all
            .iter()
            .filter(|c| request.selected_ids.contains(&c.id))
            .cloned()
            .collect::<Vec<_>>();
        ensure!(selected.len() == request.selected_ids.len(), "包含过期候选，请刷新");
        payload = approved_snapshot(&task, approval.run_id, &selected)?;
        for c in all {
            operator_candidate::ActiveModel {
                id: Set(c.id),
                selected: Set(request.selected_ids.contains(&c.id)),
                ..Default::default()
            }
            .update(&tx)
            .await?;
        }
    }
    operator_approval::ActiveModel {
        id: Set(approval.id),
        status: Set(if request.approved { "approved" } else { "rejected" }.into()),
        payload_json: Set(payload),
        decided_at: Set(Some(Utc::now().naive_utc())),
        ..Default::default()
    }
    .update(&tx)
    .await?;
    operator_task::ActiveModel {
        id: Set(task.id),
        status: Set(if request.approved { "approved" } else { "ready" }.into()),
        updated_at: Set(Utc::now().naive_utc()),
        ..Default::default()
    }
    .update(&tx)
    .await?;
    tx.commit().await?;
    conversation_for_task(db, task.id).await
}

pub async fn execute_task(
    db: &DatabaseConnection,
    bili_client: &BiliClient,
    task_id: i64,
    request: ExecutionRequest,
) -> Result<ConversationDetail> {
    let _guard = FAVORITE_WRITE_LOCK.lock().await;
    let task = operator_task::Entity::find_by_id(task_id)
        .one(db)
        .await?
        .with_context(|| format!("任务 {task_id} 不存在"))?;
    ensure!(
        matches!(task.status.as_str(), "approved" | "failed"),
        "任务必须先人工批准"
    );
    let folder_id = task.folder_id.context("任务没有明确指定收藏夹")?;
    let approved = operator_approval::Entity::find()
        .filter(operator_approval::Column::TaskId.eq(task.id))
        .filter(operator_approval::Column::Id.eq(request.approval_id))
        .filter(operator_approval::Column::Status.eq("approved"))
        .order_by_desc(operator_approval::Column::Id)
        .one(db)
        .await?;
    let approval = approved.context("没有已批准的收藏变更")?;
    let action = match task.mode_public_action() {
        "add" => FavoriteWriteAction::Add,
        "remove" => FavoriteWriteAction::Remove,
        action => bail!("任务动作 {action} 不能写收藏"),
    };
    ensure!(approval.run_id.is_some(), "旧版审批，请重新预览");
    let candidates = operator_candidate::Entity::find()
        .filter(operator_candidate::Column::TaskId.eq(task.id))
        .filter(operator_candidate::Column::Selected.eq(true))
        .order_by_desc(operator_candidate::Column::Score)
        .all(db)
        .await?;
    ensure!(
        approved_snapshot(&task, approval.run_id, &candidates)? == approval.payload_json,
        "审批已过期，请重新预览"
    );
    ensure_existing_folder(db, bili_client, folder_id).await?;
    let offline = model_services::is_demo();
    let members = if !offline {
        Some(folder_members(db, bili_client, folder_id).await?)
    } else {
        None
    };

    let now = Utc::now().naive_utc();
    let run = operator_run::ActiveModel {
        id: Default::default(),
        task_id: Set(task.id),
        status: Set("running".to_string()),
        phase: Set("writing".to_string()),
        current: Set(0),
        total: Set(candidates.len() as i64),
        message: Set("按每批最多 5 条串行写入".to_string()),
        risk_state: Set("clear".to_string()),
        cooldown_until: Set(None),
        started_at: Set(now),
        finished_at: Set(None),
        created_at: Set(now),
    }
    .insert(db)
    .await?;

    let mut completed = Vec::<i64>::new();
    let mut aids = Vec::<(i64, i64)>::new();
    for candidate in &candidates {
        let aid = candidate.aid.context("缺少 aid")?;
        let idempotency_key = format!("{}:{}:{}:{}", approval.id, folder_id, candidate.bvid, candidate.action);
        let existing = operator_favorite_change::Entity::find()
            .filter(operator_favorite_change::Column::IdempotencyKey.eq(&idempotency_key))
            .one(db)
            .await?;
        if existing
            .as_ref()
            .is_some_and(|change| matches!(change.status.as_str(), "succeeded" | "simulated"))
        {
            completed.push(candidate.id);
            continue;
        }
        if existing.is_none() {
            if matches!(action, FavoriteWriteAction::Remove) {
                operator_favorite_snapshot::ActiveModel {
                    id: Default::default(),
                    task_id: Set(task.id),
                    folder_id: Set(folder_id),
                    bvid: Set(candidate.bvid.clone()),
                    action: Set("remove".to_string()),
                    payload_json: Set(json!({
                        "candidate": {
                            "id": candidate.id,
                            "aid": candidate.aid,
                            "bvid": candidate.bvid,
                            "title": candidate.title,
                            "upperId": candidate.upper_id,
                            "upperName": candidate.upper_name,
                            "reason": candidate.reason,
                            "evidence": candidate.evidence_json,
                        },
                        "folderId": folder_id,
                        "recoverable": true
                    })),
                    created_at: Set(Utc::now().naive_utc()),
                }
                .insert(db)
                .await?;
            }
            operator_favorite_change::ActiveModel {
                id: Default::default(),
                task_id: Set(task.id),
                run_id: Set(Some(run.id)),
                folder_id: Set(folder_id),
                bvid: Set(candidate.bvid.clone()),
                action: Set(match action {
                    FavoriteWriteAction::Add => "add",
                    FavoriteWriteAction::Remove => "remove",
                }
                .to_string()),
                status: Set("pending".to_string()),
                before_json: Set(Some(json!({"confirmedFolderId": folder_id}))),
                after_json: Set(None),
                idempotency_key: Set(idempotency_key.clone()),
                error: Set(None),
                created_at: Set(Utc::now().naive_utc()),
                executed_at: Set(None),
            }
            .insert(db)
            .await?;
        }
        // Reconcile ambiguous delivery (connection lost after sending) before any retry.
        if members
            .as_ref()
            .is_some_and(|rows| rows.iter().any(|m| m.aid == aid) == (action == FavoriteWriteAction::Add))
        {
            operator_favorite_change::Entity::update_many()
                .filter(operator_favorite_change::Column::IdempotencyKey.eq(&idempotency_key))
                .col_expr(
                    operator_favorite_change::Column::Status,
                    sea_orm::sea_query::Expr::value("succeeded"),
                )
                .col_expr(
                    operator_favorite_change::Column::ExecutedAt,
                    sea_orm::sea_query::Expr::value(Some(Utc::now().naive_utc())),
                )
                .exec(db)
                .await?;
            completed.push(candidate.id);
        } else {
            aids.push((candidate.id, aid));
        }
    }
    for chunk in aids.chunks(5) {
        let aid_values = chunk.iter().map(|(_, aid)| *aid).collect::<Vec<_>>();
        let write_result = if offline {
            Ok(())
        } else {
            write_favorite_batch(bili_client, action, folder_id, &aid_values).await
        };
        match write_result {
            Ok(()) => {
                for (candidate_id, _) in chunk {
                    completed.push(*candidate_id);
                    if let Some(candidate) = candidates.iter().find(|candidate| candidate.id == *candidate_id) {
                        operator_favorite_change::Entity::update_many()
                            .col_expr(
                                operator_favorite_change::Column::Status,
                                sea_orm::sea_query::Expr::value(if offline { "simulated" } else { "succeeded" }),
                            )
                            .col_expr(
                                operator_favorite_change::Column::ExecutedAt,
                                sea_orm::sea_query::Expr::value(Some(Utc::now().naive_utc())),
                            )
                            .filter(operator_favorite_change::Column::IdempotencyKey.eq(format!(
                                "{}:{}:{}:{}",
                                approval.id, folder_id, candidate.bvid, candidate.action
                            )))
                            .exec(db)
                            .await?;
                    }
                }
            }
            Err(error) => {
                bili_client.note_risk_error(&error);
                let error = error.context(format!(
                    "已确认 {}/{} 条，另 {} 条待核实，重试时将先核对收藏夹",
                    completed.len(),
                    candidates.len(),
                    candidates.len() - completed.len()
                ));
                fail_run(db, run.id, &error, bili_client).await?;
                operator_run::ActiveModel {
                    id: Set(run.id),
                    current: Set(completed.len() as i64),
                    ..Default::default()
                }
                .update(db)
                .await?;
                operator_task::ActiveModel {
                    id: Set(task.id),
                    status: Set("failed".to_string()),
                    updated_at: Set(Utc::now().naive_utc()),
                    ..Default::default()
                }
                .update(db)
                .await?;
                return conversation_for_task(db, task.id).await;
            }
        }
        operator_run::ActiveModel {
            id: Set(run.id),
            current: Set(completed.len() as i64),
            message: Set(format!("已处理 {}/{}", completed.len(), candidates.len())),
            ..Default::default()
        }
        .update(db)
        .await?;
    }
    let artifact = json!({
        "action": match action {
            FavoriteWriteAction::Add => "add",
            FavoriteWriteAction::Remove => "remove",
        },
        "folderId": folder_id,
        "candidateCount": candidates.len(),
        "completedCount": completed.len(),
        "simulated": offline,
        "approvalId": approval.id,
        "batchLimit": 5
    });
    operator_artifact::ActiveModel {
        id: Default::default(),
        task_id: Set(task.id),
        run_id: Set(Some(run.id)),
        kind: Set("favorite_write_result".to_string()),
        title: Set("收藏变更执行结果".to_string()),
        content_type: Set("application/json".to_string()),
        content: Set(serde_json::to_string_pretty(&artifact)?),
        created_at: Set(Utc::now().naive_utc()),
    }
    .insert(db)
    .await?;
    operator_run::ActiveModel {
        id: Set(run.id),
        status: Set(if completed.len() == candidates.len() {
            "completed".to_string()
        } else {
            "failed".to_string()
        }),
        phase: Set("finished".to_string()),
        current: Set(completed.len() as i64),
        message: Set(if offline {
            "演示模式：变更已模拟，未向 B 站发送".to_string()
        } else {
            "收藏变更写入完成".to_string()
        }),
        finished_at: Set(Some(Utc::now().naive_utc())),
        ..Default::default()
    }
    .update(db)
    .await?;
    operator_task::ActiveModel {
        id: Set(task.id),
        status: Set(if completed.len() == candidates.len() {
            "completed".to_string()
        } else {
            "failed".to_string()
        }),
        updated_at: Set(Utc::now().naive_utc()),
        ..Default::default()
    }
    .update(db)
    .await?;
    operator_approval::ActiveModel {
        id: Set(approval.id),
        status: Set("executed".into()),
        ..Default::default()
    }
    .update(db)
    .await?;
    conversation_for_task(db, task.id).await
}

pub async fn compact_conversation(db: &DatabaseConnection, conversation_id: i64) -> Result<ConversationDetail> {
    let messages = operator_message::Entity::find()
        .filter(operator_message::Column::ConversationId.eq(conversation_id))
        .order_by_asc(operator_message::Column::Id)
        .all(db)
        .await?;
    let mut context = operator_conversation::Entity::find_by_id(conversation_id)
        .one(db)
        .await?
        .context("会话不存在")?
        .context_json;
    if !context.is_object() {
        context = json!({});
    }
    // A deterministic extractive prefix with an explicit boundary; the recent tail stays verbatim.
    let old = &messages[..messages.len().saturating_sub(6)];
    if let Some(last) = old.last() {
        let per_message = (4000 / old.len()).clamp(28, 180);
        let mut excerpts = old
            .iter()
            .map(|m| format!("{}: {}", m.role, truncate(&m.content, per_message)))
            .collect::<Vec<_>>();
        if excerpts.len() > 100 {
            excerpts.drain(40..excerpts.len() - 60);
        }
        let summary = excerpts.join("\n");
        context["compressedThrough"] = json!(last.id);
        operator_conversation::ActiveModel {
            id: Set(conversation_id),
            summary: Set(summary),
            context_json: Set(context),
            status: Set("compressed".into()),
            updated_at: Set(Utc::now().naive_utc()),
            ..Default::default()
        }
        .update(db)
        .await?;
    }
    load_conversation(db, conversation_id).await
}

pub async fn execute_tool(db: &DatabaseConnection, tool: &str, query: AnalyticsQuery) -> Result<ToolEnvelope> {
    execute_analytics(db, AnalyticsTool::parse(tool)?, &query).await
}

pub async fn search_users(
    db: &DatabaseConnection,
    bili_client: &BiliClient,
    keyword: &str,
    page: u64,
    page_size: u64,
) -> Result<SearchPage<SearchUser>> {
    if std::env::var("BILI_EYE_OPERATOR_DEMO").as_deref() == Ok("1") {
        let keyword = keyword.to_lowercase();
        let videos = video::Entity::find()
            .order_by_desc(video::Column::Pubtime)
            .limit(500)
            .all(db)
            .await?;
        let mut users = std::collections::BTreeMap::new();
        for video in videos {
            if !keyword.is_empty()
                && !video.upper_name.to_lowercase().contains(&keyword)
                && video.upper_id.to_string() != keyword
            {
                continue;
            }
            users.entry(video.upper_id).or_insert_with(|| SearchUser {
                mid: video.upper_id,
                uname: video.upper_name.clone(),
                face: video.upper_face.clone(),
                sign: "本地演示 UP".to_string(),
                fans: 0,
                videos: 1,
                official: "本地夹具".to_string(),
            });
        }
        let mut items = users.into_values().collect::<Vec<_>>();
        let total = items.len() as u64;
        let page_size = page_size.clamp(1, 50);
        items = items
            .into_iter()
            .skip(page.saturating_sub(1).saturating_mul(page_size) as usize)
            .take(page_size as usize)
            .collect();
        return Ok(SearchPage {
            page,
            page_size,
            total,
            items,
        });
    }
    let credential = current_credential()?;
    bili_client
        .operator_search_users(&credential, keyword, page, page_size)
        .await
}

pub async fn search_videos(
    db: &DatabaseConnection,
    bili_client: &BiliClient,
    keyword: &str,
    page: u64,
    page_size: u64,
) -> Result<SearchPage<SearchVideo>> {
    if std::env::var("BILI_EYE_OPERATOR_DEMO").as_deref() == Ok("1") {
        let keyword = keyword.to_lowercase();
        let videos = video::Entity::find()
            .order_by_desc(video::Column::Pubtime)
            .limit(500)
            .all(db)
            .await?;
        let mut items = videos
            .into_iter()
            .filter(|video| {
                keyword.is_empty()
                    || video.name.to_lowercase().contains(&keyword)
                    || video.intro.to_lowercase().contains(&keyword)
                    || video.upper_name.to_lowercase().contains(&keyword)
                    || video
                        .tags
                        .as_ref()
                        .is_some_and(|tags| tags.0.iter().any(|tag| tag.to_lowercase().contains(&keyword)))
            })
            .map(|video| SearchVideo {
                bvid: video.bvid,
                title: video.name,
                author: video.upper_name,
                mid: video.upper_id,
                description: video.intro,
                cover: video.cover,
                duration: String::new(),
                play: 0,
                pubdate: video.pubtime.and_utc().timestamp(),
                tags: video.tags.map(|tags| tags.0).unwrap_or_default(),
            })
            .collect::<Vec<_>>();
        let total = items.len() as u64;
        let page_size = page_size.clamp(1, 50);
        items = items
            .into_iter()
            .skip(page.saturating_sub(1).saturating_mul(page_size) as usize)
            .take(page_size as usize)
            .collect();

        return Ok(SearchPage {
            page,
            page_size,
            total,
            items,
        });
    }
    let credential = current_credential()?;
    bili_client
        .operator_search_videos(&credential, keyword, page, page_size)
        .await
}

pub async fn list_favorite_folders(db: &DatabaseConnection, bili_client: &BiliClient) -> Result<Vec<FavoriteFolder>> {
    if std::env::var("BILI_EYE_OPERATOR_DEMO").as_deref() == Ok("1") {
        let folders = favorite::Entity::find()
            .order_by_asc(favorite::Column::FId)
            .all(db)
            .await?;
        let mut result = Vec::with_capacity(folders.len());
        for folder in folders {
            let media_count = video::Entity::find()
                .filter(video::Column::FavoriteId.eq(Some(folder.id)))
                .count(db)
                .await? as i64;
            result.push(FavoriteFolder {
                id: folder.f_id,
                name: folder.name,
                media_count,
                privacy: 0,
                cover: String::new(),
            });
        }
        return Ok(result);
    }
    let credential = current_credential()?;
    bili_client
        .operator_favorite_folders(&credential, credential.dedeuserid.parse().unwrap_or_default())
        .await
}

pub async fn create_favorite_folder(
    db: &DatabaseConnection,
    bili_client: &BiliClient,
    name: &str,
    privacy: i64,
) -> Result<FavoriteFolder> {
    ensure!(!name.trim().is_empty(), "收藏夹名称不能为空");
    let _guard = FAVORITE_WRITE_LOCK.lock().await;
    if std::env::var("BILI_EYE_OPERATOR_DEMO").as_deref() == Ok("1") {
        let next_id = favorite::Entity::find()
            .order_by_desc(favorite::Column::FId)
            .one(db)
            .await?
            .map(|folder| folder.f_id + 1)
            .unwrap_or(990_100_001);
        let now = Utc::now().naive_utc();
        favorite::ActiveModel {
            id: Default::default(),
            f_id: Set(next_id),
            name: Set(name.trim().to_string()),
            path: Set(format!("__bili_eye_demo__/favorite/{next_id}")),
            created_at: Set(now.to_string()),
            latest_row_at: Set(now),
            rule: Set(None),
            filter_option: Set(None),
            enabled: Set(false),
            save_options: Set(None),
        }
        .insert(db)
        .await?;
        return Ok(FavoriteFolder {
            id: next_id,
            name: name.trim().to_string(),
            media_count: 0,
            privacy,
            cover: String::new(),
        });
    }
    let credential = current_credential()?;
    bili_client
        .operator_create_favorite_folder(&credential, name.trim(), privacy)
        .await
}

pub async fn video_detail(bili_client: &BiliClient, bvid: &str) -> Result<OperatorVideoDetail> {
    let credential = current_credential()?;
    bili_client.operator_video_detail(&credential, bvid).await
}

pub async fn sample_video_frames(bili_client: &BiliClient, bvid: &str, evidence_key: &str) -> Result<Vec<String>> {
    let credential = current_credential()?;
    let detail = bili_client.operator_video_detail(&credential, bvid).await?;
    bili_client
        .operator_sample_frames(&credential, &detail, evidence_key)
        .await
}

pub async fn favorite_resources(
    bili_client: &BiliClient,
    folder_id: i64,
    page: u64,
    page_size: u64,
) -> Result<Vec<FavoriteResource>> {
    let credential = current_credential()?;
    bili_client
        .operator_favorite_resources(&credential, folder_id, page, page_size)
        .await
}

async fn execute_tool_request(db: &DatabaseConnection, run_id: i64, request: &ToolRequest) -> Result<ToolEnvelope> {
    let tool = AnalyticsTool::parse(&request.tool)?;
    let query: AnalyticsQuery =
        serde_json::from_value(request.arguments.clone()).context("分析参数无效，请检查范围和字段类型")?;
    let started = Instant::now();
    let call = operator_tool_call::ActiveModel {
        id: Default::default(),
        run_id: Set(run_id),
        tool_name: Set(request.tool.clone()),
        arguments_json: Set(request.arguments.clone()),
        result_json: Set(None),
        status: Set("running".to_string()),
        cost_ms: Set(0),
        created_at: Set(Utc::now().naive_utc()),
    }
    .insert(db)
    .await?;
    match execute_analytics(db, tool, &query).await {
        Ok(result) => {
            operator_tool_call::ActiveModel {
                id: Set(call.id),
                status: Set("completed".to_string()),
                result_json: Set(Some(serde_json::to_value(&result)?)),
                cost_ms: Set(started.elapsed().as_millis() as i64),
                ..Default::default()
            }
            .update(db)
            .await?;
            Ok(result)
        }
        Err(error) => {
            operator_tool_call::ActiveModel {
                id: Set(call.id),
                status: Set("failed".to_string()),
                result_json: Set(Some(json!({"error": error.to_string()}))),
                cost_ms: Set(started.elapsed().as_millis() as i64),
                ..Default::default()
            }
            .update(db)
            .await?;
            let _ = call;
            Err(error)
        }
    }
}

async fn apply_plan(
    db: &DatabaseConnection,
    task: &operator_task::Model,
    plan: &OperatorPlan,
    context: &Value,
    rules_json: &mut Value,
) -> Result<String> {
    // Model output is never allowed to redirect a folder chosen in the UI.
    let folder_id = context["selectedFolderId"].as_i64();
    let folder_name = context["selectedFolderName"].as_str().map(ToOwned::to_owned);
    let waiting_for_favorite =
        plan.mode == "favorite_maintenance" && (folder_id.is_none() || plan.favorite_action == "none");
    let status = if !plan.questions.is_empty() || waiting_for_favorite {
        "waiting_for_user"
    } else if plan.mode != "favorite_maintenance" && plan.answer.as_deref().is_some_and(|a| !a.trim().is_empty()) {
        "completed"
    } else {
        "ready"
    };
    *rules_json = json!({
        "folderId": folder_id,
        "folderName": folder_name,
        "action": plan.favorite_action,
        "keywords": plan.keywords,
        "searchTerms": plan.search_terms,
        "exclusions": plan.exclusions,
        "lastQuestions": plan.questions
    });
    operator_task::ActiveModel {
        id: Set(task.id),
        title: Set(if plan.title.trim().is_empty() {
            task.title.clone()
        } else {
            plan.title.clone()
        }),
        mode: Set(plan.mode.clone()),
        status: Set(status.to_string()),
        goal: Set(if plan.goal.trim().is_empty() {
            task.goal.clone()
        } else {
            plan.goal.clone()
        }),
        context_json: Set(context.clone()),
        rules_json: Set(rules_json.clone()),
        plan_json: Set(Some(serde_json::to_value(plan)?)),
        folder_id: Set(folder_id),
        folder_name: Set(folder_name),
        updated_at: Set(Utc::now().naive_utc()),
        ..Default::default()
    }
    .update(db)
    .await?;
    operator_rule::Entity::update_many()
        .filter(operator_rule::Column::TaskId.eq(task.id))
        .col_expr(operator_rule::Column::Active, sea_orm::sea_query::Expr::value(false))
        .exec(db)
        .await?;
    let mut rule_values = Vec::<(String, String)>::new();
    if let Some(folder_id) = folder_id {
        rule_values.push(("folder".to_string(), folder_id.to_string()));
    }
    rule_values.push(("action".to_string(), plan.favorite_action.clone()));
    rule_values.extend(
        plan.keywords
            .iter()
            .map(|keyword| ("keyword".to_string(), keyword.clone())),
    );
    rule_values.extend(
        plan.exclusions
            .iter()
            .map(|exclusion| ("exclusion".to_string(), exclusion.clone())),
    );
    for (kind, value) in rule_values {
        upsert_rule(db, task.id, &kind, &value, "assistant_plan").await?;
    }
    for message in plan.questions.iter() {
        upsert_rule(db, task.id, "question", message, "ambiguity").await?;
    }
    Ok(status.to_string())
}

async fn upsert_rule(db: &DatabaseConnection, task_id: i64, kind: &str, value: &str, source: &str) -> Result<()> {
    let now = Utc::now().naive_utc();
    operator_rule::Entity::insert(operator_rule::ActiveModel {
        id: Default::default(),
        task_id: Set(task_id),
        kind: Set(kind.to_string()),
        value: Set(value.to_string()),
        source: Set(source.to_string()),
        active: Set(true),
        created_at: Set(now),
        updated_at: Set(now),
    })
    .on_conflict(
        OnConflict::columns([
            operator_rule::Column::TaskId,
            operator_rule::Column::Kind,
            operator_rule::Column::Value,
        ])
        .update_columns([
            operator_rule::Column::Active,
            operator_rule::Column::Source,
            operator_rule::Column::UpdatedAt,
        ])
        .to_owned(),
    )
    .exec(db)
    .await?;
    Ok(())
}

async fn persist_usage(
    db: &DatabaseConnection,
    conversation_id: Option<i64>,
    task_id: Option<i64>,
    run_id: Option<i64>,
    status: &SidecarStatus,
    decision: &crate::operator::sidecar::DecisionResponse,
) -> Result<()> {
    operator_usage::ActiveModel {
        id: Default::default(),
        conversation_id: Set(conversation_id),
        task_id: Set(task_id),
        run_id: Set(run_id),
        provider: Set(status.provider.clone().unwrap_or_else(|| "unknown".to_string())),
        model: Set(status.model.clone().unwrap_or_else(|| "unknown".to_string())),
        prompt_tokens: Set(decision.prompt_tokens),
        completion_tokens: Set(decision.completion_tokens),
        total_tokens: Set(decision.prompt_tokens + decision.completion_tokens),
        // Legacy schema is NOT NULL. -1 means unknown, never display as a free call.
        cost_micros: Set(-1),
        created_at: Set(Utc::now().naive_utc()),
    }
    .insert(db)
    .await?;
    Ok(())
}

struct PreviewResult {
    candidate_count: usize,
    message: String,
}

async fn collect_task_preview(
    db: &DatabaseConnection,
    bili_client: &BiliClient,
    task: &operator_task::Model,
    run_id: i64,
) -> Result<PreviewResult> {
    let plan: OperatorPlan =
        serde_json::from_value(task.plan_json.clone().context("任务缺少计划")?).context("任务计划损坏")?;
    let mut tool_results = Vec::new();
    for request in &plan.tool_requests {
        let result = execute_tool_request(db, run_id, request).await?;
        tool_results.push(serde_json::to_value(&result)?);
    }
    if !tool_results.is_empty() {
        operator_artifact::ActiveModel {
            id: Default::default(),
            task_id: Set(task.id),
            run_id: Set(Some(run_id)),
            kind: Set("analysis".to_string()),
            title: Set("Operator 分析结果".to_string()),
            content_type: Set("application/json".to_string()),
            content: Set(serde_json::to_string_pretty(&json!({
                "plan": task.plan_json,
                "tools": tool_results
            }))?),
            created_at: Set(Utc::now().naive_utc()),
        }
        .insert(db)
        .await?;
    }
    if plan.mode != "favorite_maintenance" {
        return Ok(PreviewResult {
            candidate_count: 0,
            message: if tool_results.is_empty() {
                "任务已完成".to_string()
            } else {
                format!("已完成 {} 个只读分析工具", tool_results.len())
            },
        });
    }
    let folder_id = task.folder_id.context("任务没有明确指定收藏夹")?;
    ensure_existing_folder(db, bili_client, folder_id).await?;
    let candidates = build_local_candidates(db, bili_client, task, &plan, run_id).await?;
    Ok(PreviewResult {
        candidate_count: candidates,
        message: if candidates == 0 {
            "没有符合条件的视频，未生成审批，也未更改收藏".to_string()
        } else {
            "候选预览已生成，等待人工确认".to_string()
        },
    })
}

async fn build_local_candidates(
    db: &DatabaseConnection,
    bili_client: &BiliClient,
    task: &operator_task::Model,
    plan: &OperatorPlan,
    run_id: i64,
) -> Result<usize> {
    operator_candidate::Entity::delete_many()
        .filter(operator_candidate::Column::TaskId.eq(task.id))
        .exec(db)
        .await?;
    let chosen = requested_videos(db, task.conversation_id.context("缺少会话")?, &task.context_json).await?;
    let explicit = !chosen.is_empty();
    let mut verified = std::collections::BTreeMap::new();
    let mut videos = Vec::new();
    if plan.favorite_action == "remove" {
        for m in folder_members(db, bili_client, task.folder_id.context("请选择收藏夹")?).await? {
            if m.bvid.is_empty() || (explicit && !chosen.contains(&m.bvid)) {
                continue;
            }
            if m.aid > 0 {
                verified.insert(m.bvid.clone(), m.aid);
            }
            videos.push(video::Model {
                bvid: m.bvid,
                name: m.title,
                upper_id: m.upper_id,
                upper_name: m.upper_name,
                cover: m.cover,
                ..Default::default()
            });
        }
        ensure!(
            !explicit || chosen.iter().all(|bv| videos.iter().any(|v| v.bvid == *bv)),
            "所选视频不全在目标收藏夹中，请重新选择"
        );
    } else if explicit && !model_services::is_demo() {
        for bv in &chosen {
            let detail = video_detail(bili_client, bv).await?;
            ensure!(detail.bvid == *bv && detail.aid > 0, "未能核实所选视频");
            verified.insert(bv.clone(), detail.aid);
            videos.push(video::Model {
                bvid: detail.bvid,
                name: detail.title,
                upper_id: detail.owner_mid,
                upper_name: detail.owner_name,
                cover: detail.cover,
                intro: detail.description,
                ..Default::default()
            });
        }
    } else {
        let mut find = video::Entity::find();
        if explicit {
            find = find.filter(video::Column::Bvid.is_in(chosen.clone()));
        }
        videos = find.order_by_desc(video::Column::Pubtime).limit(300).all(db).await?;
    }
    let mut unique = std::collections::BTreeSet::new();
    videos.retain(|v| unique.insert(v.bvid.clone()));
    let exclusions = plan
        .exclusions
        .iter()
        .map(|value| value.to_lowercase())
        .collect::<Vec<_>>();
    let excluded_mids = exclusions
        .iter()
        .filter_map(|value| {
            value
                .strip_prefix("mid:")
                .and_then(|value| value.trim().parse::<i64>().ok())
        })
        .collect::<std::collections::BTreeSet<_>>();
    let mut rows = Vec::new();
    for video in videos {
        if excluded_mids.contains(&video.upper_id) {
            continue;
        }
        let haystack = format!("{} {} {}", video.name, video.intro, video.upper_name).to_lowercase();
        if exclusions
            .iter()
            .filter(|value| !value.starts_with("mid:"))
            .any(|exclusion| !exclusion.is_empty() && haystack.contains(exclusion))
        {
            continue;
        }
        let hits = plan
            .keywords
            .iter()
            .filter(|keyword| haystack.contains(&keyword.to_lowercase()))
            .count();
        if !explicit && !plan.keywords.is_empty() && hits == 0 {
            continue;
        }
        let score = if plan.keywords.is_empty() {
            0.5
        } else {
            0.5 + 0.5 * hits as f64 / plan.keywords.len() as f64
        };
        rows.push((video, score, hits));
    }
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    if explicit {
        ensure!(rows.len() == chosen.len(), "所选视频与排除条件冲突或已失效，请重新选择");
    }
    rows.truncate(20);
    let count = rows.len();
    for (video, score, hits) in rows {
        let aid = if let Some(aid) = verified.get(&video.bvid) {
            Some(*aid)
        } else {
            let local = video_stat::Entity::find()
                .filter(video_stat::Column::Bvid.eq(video.bvid.clone()))
                .order_by_desc(video_stat::Column::RecordedAt)
                .one(db)
                .await?
                .and_then(|stat| stat.aid);
            if local.is_none() && !model_services::is_demo() {
                let detail = video_detail(bili_client, &video.bvid).await?;
                ensure!(detail.bvid == video.bvid, "BV 与详情不匹配");
                Some(detail.aid)
            } else {
                local
            }
        };
        let action = if plan.favorite_action == "remove" {
            "remove"
        } else {
            "add"
        };
        let evidence = json!({
            "frames": [
                {"label": "片头", "url": demo_frame_url(&video.bvid, 1)},
                {"label": "中段", "url": demo_frame_url(&video.bvid, 2)},
                {"label": "尾段", "url": demo_frame_url(&video.bvid, 3)}
            ],
            "cover": video.cover,
            "ruleHits": hits,
            "liveFrameStatus": "local_fixture"
        });
        let reason = if explicit {
            format!("你在原回答中指定的视频 · {}", video.bvid)
        } else if hits > 0 {
            format!(
                "命中 {} 个已确认关键词；UP {} 仅作为上传者元数据。",
                hits, video.upper_name
            )
        } else {
            format!("符合当前任务规则；UP {} 仅作为上传者元数据。", video.upper_name)
        };
        operator_candidate::ActiveModel {
            id: Default::default(),
            task_id: Set(task.id),
            run_id: Set(Some(run_id)),
            aid: Set(aid),
            bvid: Set(video.bvid.clone()),
            title: Set(video.name.clone()),
            upper_id: Set(video.upper_id),
            upper_name: Set(video.upper_name.clone()),
            action: Set(action.to_string()),
            selected: Set(explicit && aid.is_some()),
            score: Set(score),
            reason: Set(reason),
            evidence_json: Set(evidence),
            source_url: Set(format!("https://www.bilibili.com/video/{}", video.bvid)),
            created_at: Set(Utc::now().naive_utc()),
        }
        .insert(db)
        .await?;
    }
    Ok(count)
}

async fn requested_videos(db: &DatabaseConnection, conversation_id: i64, ctx: &Value) -> Result<Vec<String>> {
    let Some(items) = ctx.get("selectedSources") else {
        return Ok(Vec::new());
    };
    let refs = items.as_array().context("视频引用格式错误")?;
    ensure!(refs.len() <= 20, "最多指定 20 条来源");
    let mut out = Vec::new();
    for item in refs {
        let mid = item["messageId"].as_i64().context("缺少来源消息")?;
        let bv = item["bvid"].as_str().context("缺少来源 BV")?;
        let msg = operator_message::Entity::find_by_id(mid)
            .filter(operator_message::Column::ConversationId.eq(conversation_id))
            .filter(operator_message::Column::Role.eq("assistant"))
            .one(db)
            .await?
            .context("无效的来源消息")?;
        ensure!(
            msg.metadata_json
                .as_ref()
                .and_then(|m| m["sources"].as_array())
                .is_some_and(|rows| rows.iter().any(|v| v["bvid"] == bv)),
            "该回答没有此来源"
        );
        if !out.iter().any(|v| v == bv) {
            out.push(bv.to_owned());
        }
    }
    Ok(out)
}

async fn folder_members(db: &DatabaseConnection, client: &BiliClient, folder_id: i64) -> Result<Vec<FavoriteResource>> {
    if model_services::is_demo() {
        let folder = favorite::Entity::find()
            .filter(favorite::Column::FId.eq(folder_id))
            .one(db)
            .await?
            .context("收藏夹不存在")?;
        return Ok(video::Entity::find()
            .filter(video::Column::FavoriteId.eq(folder.id))
            .all(db)
            .await?
            .into_iter()
            .map(|v| FavoriteResource {
                aid: 0,
                bvid: v.bvid,
                title: v.name,
                cover: v.cover,
                upper_id: v.upper_id,
                upper_name: v.upper_name,
            })
            .collect());
    }
    let folder = list_favorite_folders(db, client)
        .await?
        .into_iter()
        .find(|f| f.id == folder_id)
        .context("目标收藏夹不存在")?;
    let total = usize::try_from(folder.media_count)?;
    ensure!(total <= 2000, "收藏夹超过 2000 条，无法在本次预算内核实，已取消操作");
    let mut rows = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for page in 1..=total.div_ceil(20) {
        for row in favorite_resources(client, folder_id, page as u64, 20).await? {
            ensure!(row.aid > 0 && seen.insert(row.aid), "收藏夹分页异常，请刷新重试");
            rows.push(row);
        }
    }
    ensure!(rows.len() == total, "收藏夹内容已变化，本次未执行，请刷新重试");
    Ok(rows)
}

async fn ensure_existing_folder(db: &DatabaseConnection, bili_client: &BiliClient, folder_id: i64) -> Result<()> {
    if std::env::var("BILI_EYE_OPERATOR_DEMO").as_deref() == Ok("1") {
        let exists = favorite::Entity::find()
            .filter(favorite::Column::FId.eq(folder_id))
            .one(db)
            .await?
            .is_some();
        ensure!(exists, "folder_id {folder_id} 不在已明确选择的本地收藏夹列表中");
        return Ok(());
    }
    let credential = VersionedConfig::get().read().credential.clone();
    ensure!(!credential.sessdata.is_empty(), "B 站凭据未配置");
    let folders = bili_client
        .operator_favorite_folders(&credential, credential.dedeuserid.parse().unwrap_or_default())
        .await?;
    ensure!(
        folders.iter().any(|folder| folder.id == folder_id),
        "folder_id {folder_id} 不存在或不是可写收藏夹"
    );
    Ok(())
}

async fn write_favorite_batch(
    bili_client: &BiliClient,
    action: FavoriteWriteAction,
    folder_id: i64,
    aids: &[i64],
) -> Result<()> {
    let credential = VersionedConfig::get().read().credential.clone();
    bili_client
        .operator_write_favorites(&credential, action, folder_id, aids)
        .await?;
    Ok(())
}

async fn fail_run(db: &DatabaseConnection, run_id: i64, error: &anyhow::Error, bili_client: &BiliClient) -> Result<()> {
    let risk_seconds = bili_client.risk_cooldown_seconds();
    operator_run::ActiveModel {
        id: Set(run_id),
        status: Set("failed".to_string()),
        phase: Set("stopped".to_string()),
        message: Set(error.to_string()),
        risk_state: Set(if risk_seconds > 0 {
            "cooldown".to_string()
        } else {
            "error".to_string()
        }),
        cooldown_until: Set(
            (risk_seconds > 0).then(|| Utc::now().naive_utc() + chrono::Duration::seconds(risk_seconds as i64))
        ),
        finished_at: Set(Some(Utc::now().naive_utc())),
        ..Default::default()
    }
    .update(db)
    .await?;
    Ok(())
}

async fn conversation_for_task(db: &DatabaseConnection, task_id: i64) -> Result<ConversationDetail> {
    let task = operator_task::Entity::find_by_id(task_id)
        .one(db)
        .await?
        .context("任务不存在")?;
    let conversation_id = task.conversation_id.context("任务没有关联会话")?;
    load_conversation(db, conversation_id).await
}

async fn update_conversation_after_message(
    db: &DatabaseConnection,
    conversation: &operator_conversation::Model,
    task_id: i64,
    assistant_text: &str,
) -> Result<()> {
    let now = Utc::now().naive_utc();
    operator_conversation::ActiveModel {
        id: Set(conversation.id),
        task_id: Set(Some(task_id)),
        status: Set("active".to_string()),
        summary: if conversation.context_json["compressedThrough"].is_i64() {
            Default::default()
        } else {
            Set(truncate(assistant_text, 300))
        },
        updated_at: Set(now),
        last_message_at: Set(now),
        title: Set(if conversation.title == "新的维护对话" {
            truncate(assistant_text, 36)
        } else {
            conversation.title.clone()
        }),
        ..Default::default()
    }
    .update(db)
    .await?;
    Ok(())
}

fn assistant_plan_message(plan: &OperatorPlan, status: &str) -> String {
    if status == "waiting_for_user" {
        let questions = if plan.questions.is_empty() {
            "请选择一个明确的已有收藏夹与收藏动作。".to_string()
        } else {
            plan.questions.join(" ")
        };
        format!("需要你补充信息后再运行：{questions}")
    } else if plan.mode == "favorite_maintenance" {
        format!(
            "已生成收藏维护计划。规则：{}；排除：{}。下一步运行候选预览，写入前还会要求人工确认。",
            if plan.keywords.is_empty() {
                plan.search_terms.join("、")
            } else {
                plan.keywords.join("、")
            },
            if plan.exclusions.is_empty() {
                "无".to_string()
            } else {
                plan.exclusions.join("、")
            }
        )
    } else if let Some(answer) = plan.answer.as_deref().filter(|s| !s.trim().is_empty()) {
        answer.to_owned()
    } else {
        format!(
            "已生成{}计划，包含 {} 个只读工具请求。运行后可查看结构化结果与数据覆盖范围。",
            if plan.mode == "analysis" { "分析" } else { "检索" },
            plan.tool_requests.len()
        )
    }
}

trait TaskModeExt {
    fn mode_public_action(&self) -> &str;
}

impl TaskModeExt for operator_task::Model {
    fn mode_public_action(&self) -> &str {
        self.rules_json["action"].as_str().unwrap_or("none")
    }
}

fn normalize_context(value: Value) -> Value {
    if value.is_null() {
        json!({})
    } else {
        let serialized = value.to_string();
        if serialized.len() > 32 * 1024 {
            json!({"truncated": true, "summary": truncate(&serialized, 8_000)})
        } else {
            value
        }
    }
}

fn conversation_summary(conversation: &operator_conversation::Model) -> ConversationSummary {
    ConversationSummary {
        id: conversation.id,
        title: conversation.title.clone(),
        status: conversation.status.clone(),
        summary: conversation.summary.clone(),
        task_id: conversation.task_id,
        model_source_id: conversation.model_source_id,
        model_id: conversation.model_id.clone(),
        model_name: conversation.model_name.clone(),
        updated_at: conversation.updated_at.and_utc().to_rfc3339(),
        last_message_at: conversation.last_message_at.and_utc().to_rfc3339(),
    }
}

fn task_summary(task: &operator_task::Model) -> TaskSummary {
    TaskSummary {
        id: task.id,
        conversation_id: task.conversation_id,
        title: task.title.clone(),
        mode: task.mode.clone(),
        status: task.status.clone(),
        goal: task.goal.clone(),
        folder_id: task.folder_id,
        folder_name: task.folder_name.clone(),
        model_source_id: task.model_source_id,
        model_id: task.model_id.clone(),
        model_name: task.model_name.clone(),
        updated_at: task.updated_at.and_utc().to_rfc3339(),
        last_run_at: task.last_run_at.map(|value| value.and_utc().to_rfc3339()),
    }
}

fn message_view(message: &operator_message::Model) -> MessageView {
    MessageView {
        id: message.id,
        role: message.role.clone(),
        content: message.content.clone(),
        metadata: message.metadata_json.clone(),
        created_at: message.created_at.and_utc().to_rfc3339(),
    }
}

fn run_view(run: &operator_run::Model) -> RunView {
    RunView {
        id: run.id,
        status: run.status.clone(),
        phase: run.phase.clone(),
        current: run.current,
        total: run.total,
        message: run.message.clone(),
        risk_state: run.risk_state.clone(),
        cooldown_until: run.cooldown_until.map(|value| value.and_utc().to_rfc3339()),
        started_at: run.started_at.and_utc().to_rfc3339(),
        finished_at: run.finished_at.map(|value| value.and_utc().to_rfc3339()),
    }
}

fn rule_view(rule: &operator_rule::Model) -> RuleView {
    RuleView {
        id: rule.id,
        kind: rule.kind.clone(),
        value: rule.value.clone(),
        source: rule.source.clone(),
        active: rule.active,
    }
}

fn candidate_view(candidate: &operator_candidate::Model) -> CandidateView {
    CandidateView {
        id: candidate.id,
        aid: candidate.aid,
        bvid: candidate.bvid.clone(),
        title: candidate.title.clone(),
        upper_id: candidate.upper_id,
        upper_name: candidate.upper_name.clone(),
        action: candidate.action.clone(),
        selected: candidate.selected,
        score: candidate.score,
        reason: candidate.reason.clone(),
        evidence: candidate.evidence_json.clone(),
        source_url: candidate.source_url.clone(),
    }
}

fn approval_view(approval: &operator_approval::Model) -> ApprovalView {
    ApprovalView {
        id: approval.id,
        task_id: approval.task_id,
        run_id: approval.run_id,
        kind: approval.kind.clone(),
        status: approval.status.clone(),
        summary: approval.summary.clone(),
        payload: approval.payload_json.clone(),
        decided_at: approval.decided_at.map(|value| value.and_utc().to_rfc3339()),
        created_at: approval.created_at.and_utc().to_rfc3339(),
    }
}

fn demo_frame_url(bvid: &str, index: i32) -> String {
    if std::env::var("BILI_EYE_OPERATOR_DEMO").as_deref() == Ok("1") {
        format!("/operator-demo/{}-{index}.webp", bvid.to_lowercase())
    } else {
        String::new()
    }
}

fn truncate(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let value = chars.by_ref().take(max_chars).collect::<String>();
    if chars.next().is_some() {
        format!("{value}…")
    } else {
        value
    }
}

fn current_credential() -> Result<crate::bilibili::Credential> {
    let credential = VersionedConfig::get().read().credential.clone();
    ensure!(
        !credential.sessdata.is_empty() && !credential.bili_jct.is_empty(),
        "B 站凭据未配置"
    );
    Ok(credential)
}

async fn operator_sidecar(
    db: &DatabaseConnection,
    source_id: Option<i64>,
    model_id: Option<&str>,
) -> Result<Option<OperatorSidecar>> {
    if model_services::is_demo() {
        return OperatorSidecar::discover();
    }
    if let Some((source, model)) = model_services::resolve_model(db, source_id, model_id).await? {
        let api_key = if source.api_key_cipher.is_some() {
            model_services::decrypt_source_key(&source)?
        } else {
            String::new()
        };
        return OperatorSidecar::from_model_source(&source, &model, api_key).map(Some);
    }
    OperatorSidecar::discover()
}

async fn sidecar_status(db: &DatabaseConnection, source_id: Option<i64>, model_id: Option<&str>) -> SidecarStatus {
    match operator_sidecar(db, source_id, model_id).await {
        Ok(Some(sidecar)) => sidecar.status(),
        Ok(None) => OperatorSidecar::public_status(),
        Err(error) => SidecarStatus {
            available: false,
            provider: None,
            model: None,
            source: Some("model_service".to_string()),
            reason: Some(format!("模型服务不可用：{error:#}")),
        },
    }
}

#[cfg(test)]
mod tests {
    use bili_sync_migration::{Migrator, MigratorTrait};
    use sea_orm::Database;

    use super::*;

    #[tokio::test]
    async fn offline_search_approval_resume_and_compaction() -> Result<()> {
        use sea_orm::IntoActiveModel;
        // 在独立进程中启用离线夹具，不修改并行测试的环境变量。
        if !model_services::is_demo() {
            let status = std::process::Command::new(std::env::current_exe()?)
                .env("BILI_EYE_OPERATOR_DEMO", "1")
                .arg("offline_search_approval_resume_and_compaction")
                .status()?;
            ensure!(status.success(), "离线检索测试失败");
            return Ok(());
        }
        let db = Database::connect("sqlite::memory:").await?;
        Migrator::up(&db, None).await?;
        let client = BiliClient::new();
        for (id, name) in [(1, "青桥停演回应"), (2, "嘉宾访谈"), (3, "其他作品")] {
            video::Model {
                id,
                bvid: format!("BVDEMO{id:06}"),
                name: name.into(),
                upper_id: i64::from(id),
                upper_name: format!("UP{id}"),
                tags: (id == 2).then(|| vec![String::from("青桥停演")].into()),
                valid: true,
                ..Default::default()
            }
            .into_active_model()
            .insert(&db)
            .await?;
        }
        let page = search_videos(&db, &client, "青桥停演", 2, 1).await?;
        assert_eq!(page.total, 2);
        assert_eq!(page.items.len(), 1);
        let detail = create_conversation(
            &db,
            CreateConversationRequest {
                title: None,
                context: json!({}),
            },
        )
        .await?;
        let result = send_message(
            &db,
            &client,
            detail.conversation.id,
            SendMessageRequest {
                content: "青桥停演".into(),
                context: json!({}),
            },
        )
        .await?;
        let reply = result.messages.last().unwrap();
        assert!(reply.content.contains("2 条视频"));
        let sources = reply.metadata.as_ref().unwrap()["sources"].as_array().unwrap();
        assert_eq!(sources.len(), 2);
        assert_ne!(sources[0]["mid"], sources[1]["mid"]);
        assert!(result.approvals.is_empty());
        assert_eq!(result.task.unwrap().status, "completed");
        assert_eq!(operator_usage::Entity::find().count(&db).await?, 2);
        assert_eq!(reply.metadata.as_ref().unwrap()["usage"]["calls"], 2);
        let usage = operator_usage::Entity::find().all(&db).await?;
        assert_eq!(
            reply.metadata.as_ref().unwrap()["usage"]["tokens"],
            usage.iter().map(|row| row.total_tokens).sum::<i64>()
        );
        assert!(reply.metadata.as_ref().unwrap()["usage"]["costMicros"].is_null());
        assert!(usage.iter().all(|row| row.cost_micros == -1));
        let folder = create_favorite_folder(&db, &client, "fixture", 1).await?;
        for id in 1..=2 {
            video_stat::Model {
                id,
                bvid: format!("BVDEMO{id:06}"),
                aid: Some(100 + id),
                ..Default::default()
            }
            .into_active_model()
            .insert(&db)
            .await?;
        }
        let refs =
            json!([{"messageId":reply.id,"bvid":sources[0]["bvid"]},{"messageId":reply.id,"bvid":sources[1]["bvid"]}]);
        let ctx = json!({"selectedSources":refs,"selectedFolderId":folder.id,"selectedFolderName":folder.name});
        assert!(
            requested_videos(
                &db,
                detail.conversation.id,
                &json!({"selectedSources":[{"messageId":reply.id,"bvid":"BVDEMO000003"}]})
            )
            .await
            .is_err()
        );
        let planned = send_message(
            &db,
            &client,
            detail.conversation.id,
            SendMessageRequest {
                content: "把指定视频加入收藏".into(),
                context: ctx,
            },
        )
        .await?;
        let task_id = planned.task.unwrap().id;
        let preview = run_task(&db, &client, task_id).await?;
        assert_eq!(preview.candidates.len(), 2);
        let approval_id = preview.approvals[0].id;
        let selected = &preview.candidates[1];
        let decision = |folder_id| ApprovalDecisionRequest {
            approved: true,
            selected_ids: vec![selected.id],
            folder_id: Some(folder_id),
        };
        assert!(
            decide_approval(&db, approval_id, decision(folder.id + 1))
                .await
                .is_err()
        );
        let approved = decide_approval(&db, approval_id, decision(folder.id)).await?;
        assert_eq!(approved.approvals[0].payload["items"][0]["bvid"], selected.bvid);
        assert!(
            select_candidates(&db, task_id, SelectCandidatesRequest { selected_ids: vec![] })
                .await
                .is_err()
        );
        assert!(
            execute_task(
                &db,
                &client,
                task_id,
                ExecutionRequest {
                    approval_id: approval_id + 1
                }
            )
            .await
            .is_err()
        );
        let done = execute_task(&db, &client, task_id, ExecutionRequest { approval_id }).await?;
        assert_eq!(done.runs[0].current, 1);
        let changes = operator_favorite_change::Entity::find().all(&db).await?;
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].bvid, selected.bvid);
        assert_eq!(changes[0].status, "simulated");
        assert!(
            execute_task(&db, &client, task_id, ExecutionRequest { approval_id })
                .await
                .is_err()
        );

        // A new approval for the same folder and videos is distinct from retrying
        // the old one. Simulate a crash after the first ledger entry was committed.
        let preview = run_task(&db, &client, task_id).await?;
        let approval_id = preview.approvals[0].id;
        let decision = ApprovalDecisionRequest {
            approved: true,
            selected_ids: preview.candidates.iter().map(|c| c.id).collect(),
            folder_id: Some(folder.id),
        };
        decide_approval(&db, approval_id, decision).await?;
        let first = &preview.candidates[0];
        let prior = Utc::now().naive_utc() - chrono::Duration::hours(1);
        let mut saved = changes[0].clone();
        saved.id = 999;
        saved.bvid = first.bvid.clone();
        saved.idempotency_key = format!("{}:{}:{}:add", approval_id, folder.id, first.bvid);
        saved.executed_at = Some(prior);
        saved.into_active_model().insert(&db).await?;
        operator_task::ActiveModel {
            id: Set(task_id),
            status: Set("failed".into()),
            ..Default::default()
        }
        .update(&db)
        .await?;
        let retried = execute_task(&db, &client, task_id, ExecutionRequest { approval_id }).await?;
        assert_eq!(retried.runs[0].current, 2);
        assert_eq!(operator_favorite_change::Entity::find().count(&db).await?, 3);
        assert_eq!(
            operator_favorite_change::Entity::find_by_id(999)
                .one(&db)
                .await?
                .unwrap()
                .executed_at,
            Some(prior)
        );

        let pending = run_task(&db, &client, task_id).await?;
        let obsolete = pending.approvals[0].id;
        let newer = run_task(&db, &client, task_id).await?;
        assert!(
            newer
                .approvals
                .iter()
                .any(|a| a.id == obsolete && a.status == "superseded")
        );
        assert!(
            decide_approval(
                &db,
                obsolete,
                ApprovalDecisionRequest {
                    approved: true,
                    selected_ids: vec![pending.candidates[0].id],
                    folder_id: Some(folder.id)
                }
            )
            .await
            .is_err()
        );

        for n in 0..3 {
            send_message(
                &db,
                &client,
                detail.conversation.id,
                SendMessageRequest {
                    content: format!("检索 {n}"),
                    context: json!({}),
                },
            )
            .await?;
        }
        let compacted = compact_conversation(&db, detail.conversation.id).await?;
        assert!(compacted.conversation.summary.contains("青桥停演"));
        let next = send_message(
            &db,
            &client,
            detail.conversation.id,
            SendMessageRequest {
                content: "其他作品".into(),
                context: json!({}),
            },
        )
        .await?;
        assert_eq!(next.conversation.summary, compacted.conversation.summary);
        Ok(())
    }

    #[test]
    fn context_is_capped_before_persistence() {
        let context = normalize_context(json!({"blob": "a".repeat(40_000)}));
        assert_eq!(context["truncated"], true);
        assert!(context.to_string().len() < 10_000);
    }

    #[test]
    fn favorite_action_reads_persisted_task_rule() {
        let task = operator_task::Model {
            id: 1,
            conversation_id: Some(1),
            title: "fixture".to_string(),
            mode: "favorite_maintenance".to_string(),
            status: "ready".to_string(),
            goal: "fixture".to_string(),
            context_json: json!({}),
            rules_json: json!({"action": "remove"}),
            plan_json: None,
            folder_id: Some(123),
            folder_name: Some("fixture".to_string()),
            model_source_id: None,
            model_id: None,
            model_name: None,
            created_at: Utc::now().naive_utc(),
            updated_at: Utc::now().naive_utc(),
            last_run_at: None,
        };
        assert_eq!(task.mode_public_action(), "remove");
    }

    #[tokio::test]
    async fn operator_migration_enforces_folder_video_action_idempotency() -> Result<()> {
        let db = Database::connect("sqlite::memory:").await?;
        Migrator::up(&db, None).await?;
        let now = Utc::now().naive_utc();
        let change = |status: &str| operator_favorite_change::ActiveModel {
            id: Default::default(),
            task_id: Set(1),
            run_id: Set(None),
            folder_id: Set(990_020_101),
            bvid: Set("BVDEMO000012".to_string()),
            action: Set("remove".to_string()),
            status: Set(status.to_string()),
            before_json: Set(None),
            after_json: Set(None),
            idempotency_key: Set("990020101:BVDEMO000012:remove".to_string()),
            error: Set(None),
            created_at: Set(now),
            executed_at: Set(None),
        };
        change("pending").insert(&db).await?;
        assert!(change("pending").insert(&db).await.is_err());
        Ok(())
    }
}
