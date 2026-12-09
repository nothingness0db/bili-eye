use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use bili_sync_entity::{operator_conversation, operator_model, operator_model_source};
use chrono::Utc;
use futures::{SinkExt, StreamExt};
use reqwest::{Method, StatusCode, Url};
use sea_orm::sea_query::OnConflict;
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;

use crate::operator::secrets::{SecretStore, masked_secret};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPreset {
    pub key: String,
    pub name: String,
    pub group: String,
    pub description: String,
    pub auth_mode: String,
    pub icon: String,
    pub base_url: String,
    pub default_model: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EtaGatewayView {
    pub available: bool,
    pub ready: bool,
    pub detail: String,
    pub account_status: String,
    pub quota_summary: String,
    pub device_login_supported: bool,
    pub connectors: Vec<EtaConnectorView>,
    pub connections: Vec<EtaConnectionView>,
    pub quota: Vec<EtaQuotaView>,
    pub models: Vec<DiscoveredModel>,
    pub checked_at: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EtaConnectorView {
    pub id: String,
    pub name: String,
    pub flow: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EtaConnectionView {
    pub id: String,
    pub connector: String,
    pub name: String,
    pub status: String,
    pub detail: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EtaQuotaView {
    pub connection_id: Option<String>,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelView {
    pub id: i64,
    pub model_id: String,
    pub display_name: String,
    pub context_window: Option<i64>,
    pub max_tokens: Option<i64>,
    pub enabled: bool,
    pub is_default: bool,
    pub discovered: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSourceView {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub base_url: String,
    pub status: String,
    pub status_detail: String,
    pub quota_summary: String,
    pub last_checked_at: Option<String>,
    pub enabled: bool,
    pub imported_from_eta: bool,
    pub masked_secret: Option<String>,
    pub model_count: usize,
    pub default_model: Option<String>,
    pub models: Vec<ModelView>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionView {
    pub source_id: i64,
    pub source_name: String,
    pub model_id: String,
    pub model_name: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogView {
    pub sources: Vec<ModelSourceView>,
    pub presets: Vec<ModelPreset>,
    pub default_model: Option<ModelSelectionView>,
    pub eta_gateway: EtaGatewayView,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverRequest {
    pub preset_key: String,
    #[serde(default)]
    pub base_url: String,
    pub api_key: Option<String>,
    #[serde(default)]
    pub model_id: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverResponse {
    pub success: bool,
    pub status: String,
    pub message: String,
    pub models: Vec<DiscoveredModel>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredModel {
    pub model_id: String,
    pub display_name: String,
    pub context_window: Option<i64>,
    pub max_tokens: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSourceRequest {
    pub preset_key: String,
    pub name: Option<String>,
    pub base_url: String,
    pub api_key: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    pub default_model: Option<String>,
    #[serde(default)]
    pub imported_from_eta: bool,
    pub device_session: Option<Value>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSourceRequest {
    pub name: Option<String>,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub clear_api_key: Option<bool>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetEnabledRequest {
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetDefaultModelRequest {
    pub model_id: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetConversationModelRequest {
    pub source_id: Option<i64>,
    pub model_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddSourceModelsRequest {
    #[serde(default)]
    pub models: Vec<String>,
    pub default_model: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EtaLoginStartRequest {
    pub connector: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EtaLoginPollRequest {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EtaLoginSubmitRequest {
    pub id: String,
    pub api_key: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EtaConnectionRequest {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EtaConnectionEnabledRequest {
    pub id: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EtaLoginView {
    pub id: Option<String>,
    pub provider: String,
    pub status: String,
    pub message: String,
    pub device_code: Option<String>,
    pub verification_url: Option<String>,
    pub session: Option<Value>,
}

pub fn presets() -> Vec<ModelPreset> {
    [
        (
            "eta_gateway",
            "Eta Token Plan",
            "recommended",
            "外部 Eta gateway 统一管理 Codex/Grok 订阅、模型路由与配额",
            "eta_gateway",
            "eta",
            "eta://gateway",
            "",
        ),
        (
            "deepseek",
            "DeepSeek",
            "api_key",
            "通用推理与低成本文本模型",
            "api_key",
            "waves",
            "https://api.deepseek.com/v1",
            "deepseek-chat",
        ),
        (
            "moonshot_cn",
            "Moonshot China",
            "api_key",
            "Kimi 国内 API",
            "api_key",
            "moon",
            "https://api.moonshot.cn/v1",
            "moonshot-v1-8k",
        ),
        (
            "moonshot_intl",
            "Moonshot International",
            "api_key",
            "Kimi 国际 API",
            "api_key",
            "moon-star",
            "https://api.moonshot.ai/v1",
            "moonshot-v1-8k",
        ),
        (
            "openrouter",
            "OpenRouter",
            "api_key",
            "聚合多供应商模型与路由",
            "api_key",
            "route",
            "https://openrouter.ai/api/v1",
            "",
        ),
        (
            "kimi_coding",
            "Kimi for Coding",
            "api_key",
            "Kimi 编程订阅兼容接口",
            "api_key",
            "code-2",
            "https://api.kimi.com/coding/v1",
            "",
        ),
        (
            "glm_cn",
            "GLM Coding Plan CN",
            "api_key",
            "智谱国内编程套餐",
            "api_key",
            "brain",
            "https://open.bigmodel.cn/api/paas/v4",
            "glm-4.5",
        ),
        (
            "glm_global",
            "GLM Coding Plan Global",
            "api_key",
            "Z.ai 国际编程套餐",
            "api_key",
            "globe",
            "https://api.z.ai/api/paas/v4",
            "glm-4.5",
        ),
        (
            "google_ai",
            "Google AI Studio",
            "api_key",
            "Gemini OpenAI-compatible 接口",
            "api_key",
            "gem",
            "https://generativelanguage.googleapis.com/v1beta/openai",
            "gemini-2.5-pro",
        ),
        (
            "opencode_zen",
            "OpenCode Zen",
            "api_key",
            "OpenCode 多模型编程网关",
            "api_key",
            "terminal",
            "https://opencode.ai/zen/v1",
            "",
        ),
        (
            "custom_openai",
            "自定义 OpenAI-compatible",
            "custom",
            "连接任意兼容 Chat Completions 的服务",
            "api_key",
            "sliders",
            "",
            "",
        ),
    ]
    .into_iter()
    .map(
        |(key, name, group, description, auth_mode, icon, base_url, default_model)| ModelPreset {
            key: key.to_string(),
            name: name.to_string(),
            group: group.to_string(),
            description: description.to_string(),
            auth_mode: auth_mode.to_string(),
            icon: icon.to_string(),
            base_url: base_url.to_string(),
            default_model: default_model.to_string(),
        },
    )
    .collect()
}

pub fn preset(key: &str) -> Option<ModelPreset> {
    presets().into_iter().find(|preset| preset.key == key)
}

pub async fn catalog(db: &DatabaseConnection) -> Result<ModelCatalogView> {
    let eta_gateway = eta_gateway_status().await;
    sync_eta_gateway_source(db, &eta_gateway).await?;
    let sources = operator_model_source::Entity::find()
        .order_by_asc(operator_model_source::Column::Id)
        .all(db)
        .await?;
    let models = operator_model::Entity::find()
        .order_by_asc(operator_model::Column::Id)
        .all(db)
        .await?;
    let default_model = resolve_default_model(db).await?;
    let mut sources = sources
        .iter()
        .map(|source| source_view(source, &models))
        .collect::<Vec<_>>();
    sources.sort_by_key(|source| (source.kind != "eta_gateway", source.id));
    Ok(ModelCatalogView {
        sources,
        presets: presets(),
        default_model: default_model.as_ref().map(selection_view),
        eta_gateway,
    })
}

pub async fn source_detail(db: &DatabaseConnection, source_id: i64) -> Result<ModelSourceView> {
    let source = operator_model_source::Entity::find_by_id(source_id)
        .one(db)
        .await?
        .with_context(|| format!("模型服务 {source_id} 不存在"))?;
    let models = operator_model::Entity::find()
        .filter(operator_model::Column::SourceId.eq(source_id))
        .order_by_asc(operator_model::Column::Id)
        .all(db)
        .await?;
    Ok(source_view(&source, &models))
}

pub async fn discover(req: DiscoverRequest) -> Result<DiscoverResponse> {
    let preset = preset(&req.preset_key).context("未知模型服务来源")?;
    let base_url = if req.base_url.trim().is_empty() {
        preset.base_url.clone()
    } else {
        req.base_url
    };
    if preset.auth_mode == "eta_gateway" {
        let gateway = eta_gateway_status().await;
        return Ok(DiscoverResponse {
            success: gateway.ready,
            status: if gateway.ready { "ready" } else { "unconnected" }.to_string(),
            message: gateway.detail,
            models: gateway.models,
        });
    }
    if is_demo() {
        return Ok(demo_discovery(&preset, &req.model_id));
    }
    ensure_secure_base_url(&base_url)?;
    let api_key = req.api_key.unwrap_or_default();
    let discovered = discover_models(&base_url, &api_key).await;
    match discovered {
        Ok(models) if !models.is_empty() => Ok(DiscoverResponse {
            success: true,
            status: "ready".to_string(),
            message: format!("连接成功，发现 {} 个模型", models.len()),
            models,
        }),
        Ok(_) => Ok(DiscoverResponse {
            success: false,
            status: "error".to_string(),
            message: "连接成功但未发现模型；可手填模型 ID 后继续".to_string(),
            models: Vec::new(),
        }),
        Err(error) => Ok(DiscoverResponse {
            success: false,
            status: classify_status(&error),
            message: format!("模型发现失败：{error}；可手填模型 ID 后继续"),
            models: Vec::new(),
        }),
    }
}

pub async fn create_source(db: &DatabaseConnection, req: CreateSourceRequest) -> Result<ModelSourceView> {
    let preset = preset(&req.preset_key).context("未知模型服务来源")?;
    ensure!(
        preset.auth_mode != "eta_gateway",
        "Eta Token Plan 由外部 Eta gateway 自动同步，不能在 Bili Eye 重复创建"
    );
    ensure_secure_base_url(&req.base_url)?;
    let models = normalize_models(&req.models);
    ensure!(!models.is_empty(), "至少添加一个模型 ID");
    let now = Utc::now().naive_utc();
    let effective_api_key = req.api_key.clone().filter(|key| !key.trim().is_empty());
    let encrypted = effective_api_key
        .as_deref()
        .map(|key| SecretStore::load()?.encrypt(key.trim()))
        .transpose()?;
    let (status, detail, enabled) = if is_demo() {
        ("ready".to_string(), "演示连接正常".to_string(), true)
    } else {
        ("ready".to_string(), "已保存配置，等待检查".to_string(), true)
    };
    let source = operator_model_source::ActiveModel {
        id: Default::default(),
        kind: Set(preset.key),
        name: Set(req.name.unwrap_or(preset.name)),
        base_url: Set(req.base_url.trim_end_matches('/').to_string()),
        api_key_cipher: Set(encrypted.as_ref().map(|(cipher, _)| cipher.clone())),
        secret_suffix: Set(encrypted.as_ref().map(|(_, suffix)| suffix.clone())),
        status: Set(status),
        status_detail: Set(detail),
        quota_summary: Set("按量计费".to_string()),
        last_checked_at: Set(None),
        enabled: Set(enabled),
        imported_from_eta: Set(req.imported_from_eta),
        device_session_json: Set(req.device_session),
        created_at: Set(now),
        updated_at: Set(now),
    }
    .insert(db)
    .await?;
    let default_model = req
        .default_model
        .or_else(|| models.first().map(|(model, _)| model.clone()));
    for model in models {
        let model_id = model.0;
        let display_name = model.1;
        insert_model(
            db,
            source.id,
            ModelInsert {
                model_id: &model_id,
                display_name: &display_name,
                context_window: None,
                max_tokens: None,
                discovered: true,
                default_model: default_model.as_deref(),
            },
        )
        .await?;
    }
    source_detail(db, source.id).await
}

pub async fn test_source(db: &DatabaseConnection, source_id: i64) -> Result<DiscoverResponse> {
    let source = operator_model_source::Entity::find_by_id(source_id)
        .one(db)
        .await?
        .with_context(|| format!("模型服务 {source_id} 不存在"))?;
    if !source.enabled {
        return Ok(DiscoverResponse {
            success: false,
            status: "disabled".to_string(),
            message: "该模型来源已停用".to_string(),
            models: Vec::new(),
        });
    }
    if source.kind == "eta_gateway" {
        if !is_demo() {
            let _ = eta_host_call("refresh", json!({})).await;
        }
        let gateway = eta_gateway_status().await;
        sync_eta_gateway_source(db, &gateway).await?;
        return Ok(DiscoverResponse {
            success: gateway.ready,
            status: if gateway.ready { "ready" } else { "unconnected" }.to_string(),
            message: gateway.detail,
            models: gateway.models,
        });
    }
    if is_demo() {
        let result = if source.status == "auth_expired" {
            DiscoverResponse {
                success: false,
                status: "auth_expired".to_string(),
                message: "登录已失效；请通过 Eta sidecar 重新登录".to_string(),
                models: Vec::new(),
            }
        } else {
            DiscoverResponse {
                success: true,
                status: source.status.clone(),
                message: "演示连接检查成功".to_string(),
                models: Vec::new(),
            }
        };
        return Ok(result);
    }
    let api_key = decrypt_source_key(&source)?;
    let result = discover_models(&source.base_url, &api_key).await;
    let now = Utc::now().naive_utc();
    let (status, detail, success, models) = match result {
        Ok(models) if !models.is_empty() => ("ready".to_string(), "连接正常".to_string(), true, models),
        Ok(_) => (
            "error".to_string(),
            "连接成功但未返回模型".to_string(),
            false,
            Vec::new(),
        ),
        Err(error) => (classify_status(&error), error.to_string(), false, Vec::new()),
    };
    operator_model_source::ActiveModel {
        id: Set(source.id),
        status: Set(status.clone()),
        status_detail: Set(detail),
        last_checked_at: Set(Some(now)),
        updated_at: Set(now),
        ..Default::default()
    }
    .update(db)
    .await?;
    Ok(DiscoverResponse {
        success,
        status,
        message: if success {
            "连接正常".to_string()
        } else {
            "连接检查失败".to_string()
        },
        models,
    })
}

pub async fn refresh_source(db: &DatabaseConnection, source_id: i64) -> Result<ModelSourceView> {
    let result = test_source(db, source_id).await?;
    if result.success && !result.models.is_empty() {
        replace_models(db, source_id, &result.models).await?;
    }
    source_detail(db, source_id).await
}

pub async fn update_source(
    db: &DatabaseConnection,
    source_id: i64,
    req: UpdateSourceRequest,
) -> Result<ModelSourceView> {
    let source = operator_model_source::Entity::find_by_id(source_id)
        .one(db)
        .await?
        .with_context(|| format!("模型服务 {source_id} 不存在"))?;
    let mut active = operator_model_source::ActiveModel {
        id: Set(source.id),
        updated_at: Set(Utc::now().naive_utc()),
        ..Default::default()
    };
    if let Some(name) = req.name {
        ensure!(!name.trim().is_empty(), "来源名称不能为空");
        active.name = Set(name.trim().to_string());
    }
    if let Some(base_url) = req.base_url {
        ensure_secure_base_url(&base_url)?;
        active.base_url = Set(base_url.trim_end_matches('/').to_string());
    }
    if req.clear_api_key.unwrap_or(false) {
        active.api_key_cipher = Set(None);
        active.secret_suffix = Set(None);
    } else if let Some(api_key) = req.api_key.filter(|key| !key.trim().is_empty()) {
        let (cipher, suffix) = SecretStore::load()?.encrypt(api_key.trim())?;
        active.api_key_cipher = Set(Some(cipher));
        active.secret_suffix = Set(Some(suffix));
    }
    active.update(db).await?;
    source_detail(db, source_id).await
}

pub async fn set_enabled(db: &DatabaseConnection, source_id: i64, enabled: bool) -> Result<ModelSourceView> {
    let source = operator_model_source::Entity::find_by_id(source_id)
        .one(db)
        .await?
        .with_context(|| format!("模型服务 {source_id} 不存在"))?;
    let status = if enabled {
        if source.status == "disabled" {
            "ready".to_string()
        } else {
            source.status.clone()
        }
    } else {
        "disabled".to_string()
    };
    operator_model_source::ActiveModel {
        id: Set(source.id),
        enabled: Set(enabled),
        status: Set(status),
        status_detail: Set(if enabled {
            "已启用".to_string()
        } else {
            "已停用".to_string()
        }),
        updated_at: Set(Utc::now().naive_utc()),
        ..Default::default()
    }
    .update(db)
    .await?;
    source_detail(db, source_id).await
}

pub async fn delete_source(db: &DatabaseConnection, source_id: i64) -> Result<bool> {
    operator_model::Entity::delete_many()
        .filter(operator_model::Column::SourceId.eq(source_id))
        .exec(db)
        .await?;
    let result = operator_model_source::Entity::delete_by_id(source_id).exec(db).await?;
    ensure!(result.rows_affected > 0, "模型服务不存在");
    Ok(true)
}

pub async fn set_default_model(
    db: &DatabaseConnection,
    source_id: i64,
    req: SetDefaultModelRequest,
) -> Result<ModelSourceView> {
    let source = operator_model_source::Entity::find_by_id(source_id)
        .one(db)
        .await?
        .with_context(|| format!("模型服务 {source_id} 不存在"))?;
    ensure!(source.enabled, "停用的来源不能设为默认");
    let model = operator_model::Entity::find()
        .filter(operator_model::Column::SourceId.eq(source_id))
        .filter(operator_model::Column::ModelId.eq(&req.model_id))
        .one(db)
        .await?
        .with_context(|| format!("模型 {} 不存在", req.model_id))?;
    ensure!(model.enabled, "停用的模型不能设为默认");
    operator_model::Entity::update_many()
        .col_expr(
            operator_model::Column::IsDefault,
            sea_orm::sea_query::Expr::value(false),
        )
        .exec(db)
        .await?;
    operator_model::ActiveModel {
        id: Set(model.id),
        is_default: Set(true),
        ..Default::default()
    }
    .update(db)
    .await?;
    source_detail(db, source_id).await
}

pub async fn add_source_models(
    db: &DatabaseConnection,
    source_id: i64,
    req: AddSourceModelsRequest,
) -> Result<ModelSourceView> {
    let source = operator_model_source::Entity::find_by_id(source_id)
        .one(db)
        .await?
        .with_context(|| format!("模型服务 {source_id} 不存在"))?;
    let models = normalize_models(&req.models);
    ensure!(!models.is_empty(), "至少添加一个模型 ID");
    let default_model = req
        .default_model
        .or_else(|| models.first().map(|(model, _)| model.clone()));
    for (model_id, display_name) in models {
        insert_model(
            db,
            source.id,
            ModelInsert {
                model_id: &model_id,
                display_name: &display_name,
                context_window: None,
                max_tokens: None,
                discovered: false,
                default_model: default_model.as_deref(),
            },
        )
        .await?;
    }
    source_detail(db, source_id).await
}

pub async fn set_conversation_model(
    db: &DatabaseConnection,
    conversation_id: i64,
    req: SetConversationModelRequest,
) -> Result<()> {
    let conversation = operator_conversation::Entity::find_by_id(conversation_id)
        .one(db)
        .await?
        .with_context(|| format!("会话 {conversation_id} 不存在"))?;
    let (source_id, model_id, model_name) = match (req.source_id, req.model_id) {
        (Some(source_id), Some(model_id)) => {
            let source = operator_model_source::Entity::find_by_id(source_id)
                .one(db)
                .await?
                .with_context(|| format!("模型服务 {source_id} 不存在"))?;
            ensure!(source.enabled, "模型服务已停用");
            let model = operator_model::Entity::find()
                .filter(operator_model::Column::SourceId.eq(source_id))
                .filter(operator_model::Column::ModelId.eq(&model_id))
                .one(db)
                .await?
                .with_context(|| format!("模型 {model_id} 不存在"))?;
            ensure!(model.enabled, "模型已停用");
            (Some(source_id), Some(model_id), Some(model.display_name))
        }
        (None, None) => (None, None, None),
        _ => bail!("sourceId 和 modelId 必须同时设置或同时清空"),
    };
    operator_conversation::ActiveModel {
        id: Set(conversation.id),
        model_source_id: Set(source_id),
        model_id: Set(model_id),
        model_name: Set(model_name),
        updated_at: Set(Utc::now().naive_utc()),
        ..Default::default()
    }
    .update(db)
    .await?;
    Ok(())
}

pub async fn resolve_default_model(
    db: &DatabaseConnection,
) -> Result<Option<(operator_model_source::Model, operator_model::Model)>> {
    let model = operator_model::Entity::find()
        .filter(operator_model::Column::IsDefault.eq(true))
        .filter(operator_model::Column::Enabled.eq(true))
        .one(db)
        .await?;
    let Some(model) = model else {
        return Ok(None);
    };
    let source = operator_model_source::Entity::find_by_id(model.source_id)
        .one(db)
        .await?;
    Ok(source.filter(|source| source.enabled).map(|source| (source, model)))
}

pub async fn resolve_model(
    db: &DatabaseConnection,
    source_id: Option<i64>,
    model_id: Option<&str>,
) -> Result<Option<(operator_model_source::Model, operator_model::Model)>> {
    let Some(source_id) = source_id else {
        return resolve_default_model(db).await;
    };
    let Some(model_id) = model_id else {
        return resolve_default_model(db).await;
    };
    let source = operator_model_source::Entity::find_by_id(source_id).one(db).await?;
    let model = operator_model::Entity::find()
        .filter(operator_model::Column::SourceId.eq(source_id))
        .filter(operator_model::Column::ModelId.eq(model_id))
        .filter(operator_model::Column::Enabled.eq(true))
        .one(db)
        .await?;
    Ok(source.filter(|source| source.enabled).zip(model))
}

pub async fn eta_refresh(db: &DatabaseConnection) -> Result<EtaGatewayView> {
    if !is_demo() {
        eta_host_call("refresh", json!({})).await?;
    }
    let gateway = eta_gateway_status().await;
    sync_eta_gateway_source(db, &gateway).await?;
    Ok(gateway)
}

pub async fn eta_login_start(req: EtaLoginStartRequest) -> Result<EtaLoginView> {
    ensure!(!is_demo(), "演示环境未连接 Eta gateway");
    let connector = req.connector.trim();
    ensure!(!connector.is_empty(), "connector 不能为空");
    let value = eta_host_call("loginStart", json!({"connector": connector})).await?;
    Ok(parse_login_view(connector, value, "等待设备码登录"))
}

pub async fn eta_login_poll(req: EtaLoginPollRequest) -> Result<EtaLoginView> {
    ensure!(!is_demo(), "演示环境未连接 Eta gateway");
    let id = req.id.trim();
    ensure!(!id.is_empty(), "登录 ID 不能为空");
    let value = eta_host_call("loginPoll", json!({"id": id})).await?;
    Ok(parse_login_view("eta_gateway", value, "检查登录状态"))
}

pub async fn eta_login_submit(req: EtaLoginSubmitRequest) -> Result<EtaLoginView> {
    ensure!(!is_demo(), "演示环境未连接 Eta gateway");
    let id = req.id.trim();
    let api_key = req.api_key.trim();
    ensure!(!id.is_empty(), "登录 ID 不能为空");
    ensure!(!api_key.is_empty(), "API key 不能为空");
    let value = eta_host_call("loginSubmit", json!({"id": id, "apiKey": api_key})).await?;
    Ok(parse_login_view("eta_gateway", value, "正在提交凭据"))
}

pub async fn eta_login_cancel(req: EtaConnectionRequest) -> Result<bool> {
    ensure!(!is_demo(), "演示环境未连接 Eta gateway");
    let id = req.id.trim();
    ensure!(!id.is_empty(), "登录 ID 不能为空");
    eta_host_call("loginCancel", json!({"id": id})).await?;
    Ok(true)
}

pub async fn eta_set_connection_enabled(
    db: &DatabaseConnection,
    req: EtaConnectionEnabledRequest,
) -> Result<EtaGatewayView> {
    ensure!(!is_demo(), "演示环境未连接 Eta gateway");
    ensure!(!req.id.trim().is_empty(), "连接 ID 不能为空");
    eta_host_call("setEnabled", json!({"id": req.id.trim(), "enabled": req.enabled})).await?;
    let gateway = eta_gateway_status().await;
    sync_eta_gateway_source(db, &gateway).await?;
    Ok(gateway)
}

pub async fn eta_remove_connection(db: &DatabaseConnection, req: EtaConnectionRequest) -> Result<EtaGatewayView> {
    ensure!(!is_demo(), "演示环境未连接 Eta gateway");
    ensure!(!req.id.trim().is_empty(), "连接 ID 不能为空");
    eta_host_call("remove", json!({"id": req.id.trim()})).await?;
    let gateway = eta_gateway_status().await;
    sync_eta_gateway_source(db, &gateway).await?;
    Ok(gateway)
}

pub fn selection_view((source, model): &(operator_model_source::Model, operator_model::Model)) -> ModelSelectionView {
    ModelSelectionView {
        source_id: source.id,
        source_name: source.name.clone(),
        model_id: model.model_id.clone(),
        model_name: model.display_name.clone(),
    }
}

fn source_view(source: &operator_model_source::Model, models: &[operator_model::Model]) -> ModelSourceView {
    let source_models = models
        .iter()
        .filter(|model| model.source_id == source.id)
        .collect::<Vec<_>>();
    ModelSourceView {
        id: source.id,
        kind: source.kind.clone(),
        name: source.name.clone(),
        base_url: source.base_url.clone(),
        status: source.status.clone(),
        status_detail: source.status_detail.clone(),
        quota_summary: source.quota_summary.clone(),
        last_checked_at: source.last_checked_at.map(|time| time.and_utc().to_rfc3339()),
        enabled: source.enabled,
        imported_from_eta: source.imported_from_eta,
        masked_secret: masked_secret(source.secret_suffix.as_deref()),
        model_count: source_models.len(),
        default_model: source_models
            .iter()
            .find(|model| model.is_default)
            .map(|model| model.model_id.clone()),
        models: source_models
            .iter()
            .map(|model| ModelView {
                id: model.id,
                model_id: model.model_id.clone(),
                display_name: model.display_name.clone(),
                context_window: model.context_window,
                max_tokens: model.max_tokens,
                enabled: model.enabled,
                is_default: model.is_default,
                discovered: model.discovered,
            })
            .collect(),
    }
}

fn normalize_models(models: &[String]) -> Vec<(String, String)> {
    let mut normalized = Vec::<(String, String)>::new();
    for model in models {
        let model = model.trim();
        if model.is_empty() || normalized.iter().any(|(existing, _)| existing == model) {
            continue;
        }
        let display = model.rsplit('/').next().unwrap_or(model).replace(['-', '_'], " ");
        normalized.push((model.to_string(), display));
    }
    normalized
}

struct ModelInsert<'a> {
    model_id: &'a str,
    display_name: &'a str,
    context_window: Option<i64>,
    max_tokens: Option<i64>,
    discovered: bool,
    default_model: Option<&'a str>,
}

async fn insert_model(db: &DatabaseConnection, source_id: i64, model: ModelInsert<'_>) -> Result<()> {
    let explicit_default = model.default_model == Some(model.model_id);
    operator_model::Entity::insert(operator_model::ActiveModel {
        id: Default::default(),
        source_id: Set(source_id),
        model_id: Set(model.model_id.to_string()),
        display_name: Set(model.display_name.to_string()),
        context_window: Set(model.context_window),
        max_tokens: Set(model.max_tokens),
        enabled: Set(true),
        is_default: Set(explicit_default),
        discovered: Set(model.discovered),
        created_at: Set(Utc::now().naive_utc()),
    })
    .on_conflict(
        OnConflict::columns([operator_model::Column::SourceId, operator_model::Column::ModelId])
            .update_columns([
                operator_model::Column::DisplayName,
                operator_model::Column::ContextWindow,
                operator_model::Column::MaxTokens,
                operator_model::Column::Discovered,
            ])
            .to_owned(),
    )
    .exec(db)
    .await?;
    Ok(())
}

async fn replace_models(db: &DatabaseConnection, source_id: i64, models: &[DiscoveredModel]) -> Result<()> {
    let existing_default = operator_model::Entity::find()
        .filter(operator_model::Column::SourceId.eq(source_id))
        .filter(operator_model::Column::IsDefault.eq(true))
        .one(db)
        .await?
        .map(|model| model.model_id);
    operator_model::Entity::delete_many()
        .filter(operator_model::Column::SourceId.eq(source_id))
        .exec(db)
        .await?;
    for model in models {
        insert_model(
            db,
            source_id,
            ModelInsert {
                model_id: &model.model_id,
                display_name: &model.display_name,
                context_window: model.context_window,
                max_tokens: model.max_tokens,
                discovered: true,
                default_model: existing_default.as_deref(),
            },
        )
        .await?;
    }
    Ok(())
}

async fn discover_models(base_url: &str, api_key: &str) -> Result<Vec<DiscoveredModel>> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .build()?;
    let url = models_url(base_url)?;
    let mut request = client.request(Method::GET, url);
    if !api_key.is_empty() {
        request = request.bearer_auth(api_key);
    }
    let response = request.send().await?;
    let status = response.status();
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        bail!("登录失效或密钥无效（HTTP {}）", status.as_u16());
    }
    if status == StatusCode::TOO_MANY_REQUESTS {
        bail!("请求受限（HTTP 429）");
    }
    let response = response.error_for_status()?;
    let value: Value = response.json().await?;
    let items = value["data"]
        .as_array()
        .or_else(|| value.as_array())
        .map_or(&[][..], Vec::as_slice);
    let models = items
        .iter()
        .filter_map(|item| {
            let model_id = item["id"].as_str().or_else(|| item.as_str())?;
            Some(DiscoveredModel {
                model_id: model_id.to_string(),
                display_name: item["name"].as_str().unwrap_or(model_id).to_string(),
                context_window: item["context_length"]
                    .as_i64()
                    .or_else(|| item["context_window"].as_i64()),
                max_tokens: item["max_tokens"]
                    .as_i64()
                    .or_else(|| item["max_output_tokens"].as_i64()),
            })
        })
        .collect::<Vec<_>>();
    Ok(models)
}

async fn eta_gateway_status() -> EtaGatewayView {
    if is_demo() {
        return demo_eta_gateway_status();
    }
    let checked_at = Some(Utc::now().to_rfc3339());
    if eta_agent_config().is_none() {
        return EtaGatewayView {
            available: false,
            ready: false,
            detail: "未检测到运行中的 Eta host；Eta Token Plan 不可用".to_string(),
            account_status: "未连接".to_string(),
            quota_summary: "无额度信息".to_string(),
            device_login_supported: false,
            connectors: Vec::new(),
            connections: Vec::new(),
            quota: Vec::new(),
            models: Vec::new(),
            checked_at,
        };
    }
    match eta_host_subscribe("llm").await {
        Ok(snapshot) => parse_eta_gateway_snapshot(&snapshot, checked_at),
        Err(error) => EtaGatewayView {
            available: false,
            ready: false,
            detail: format!("读取 Eta llm 状态失败：{error}"),
            account_status: "状态不可用".to_string(),
            quota_summary: "无额度信息".to_string(),
            device_login_supported: false,
            connectors: Vec::new(),
            connections: Vec::new(),
            quota: Vec::new(),
            models: Vec::new(),
            checked_at,
        },
    }
}

struct EtaAgentConfig {
    endpoint: String,
    token: String,
}

fn eta_agent_config() -> Option<EtaAgentConfig> {
    let root = dirs::home_dir()?.join(".eta");
    let value: Value = serde_json::from_str(&std::fs::read_to_string(root.join("running-host.json")).ok()?).ok()?;
    let token_file = value["tokenFile"].as_str()?;
    let token = std::fs::read_to_string(token_file).ok()?.trim().to_string();
    let host = value["hostname"].as_str()?;
    let port = value["port"].as_u64()?;
    Some(EtaAgentConfig {
        endpoint: format!("ws://{host}:{port}/ws"),
        token,
    })
}

fn parse_eta_gateway_snapshot(snapshot: &Value, checked_at: Option<String>) -> EtaGatewayView {
    let sections = snapshot.get("sections").unwrap_or(snapshot);
    let accounts = sections.get("accounts").unwrap_or(&Value::Null);
    let available = accounts["ready"].as_bool().unwrap_or(false);
    let connectors = accounts["connectors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|connector| {
            let id = connector["id"].as_str()?.trim().to_string();
            if id.is_empty() {
                return None;
            }
            Some(EtaConnectorView {
                name: connector["name"].as_str().unwrap_or(&id).to_string(),
                flow: connector["flow"].as_str().unwrap_or("unknown").to_string(),
                id,
            })
        })
        .collect::<Vec<_>>();
    let connections = accounts["connections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse_eta_connection)
        .collect::<Vec<_>>();
    let quota = sections["quota"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse_eta_quota)
        .collect::<Vec<_>>();
    let models = sections["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse_eta_model)
        .collect::<Vec<_>>();
    let ready_count = connections.iter().filter(|item| item.status == "ready").count();
    let problem_count = connections
        .iter()
        .filter(|item| matches!(item.status.as_str(), "auth_expired" | "error" | "rate_limited"))
        .count();
    let account_status = if connections.is_empty() {
        "未连接模型账号".to_string()
    } else if problem_count == 0 {
        format!("{} 个连接正常", connections.len())
    } else {
        format!("{ready_count} 个连接正常，{problem_count} 个需要处理")
    };
    let quota_summary = if quota.is_empty() {
        "Eta 未提供额度摘要".to_string()
    } else {
        quota
            .iter()
            .take(2)
            .map(|item| item.summary.clone())
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let ready = available && !models.is_empty() && connections.iter().any(|item| item.enabled);
    let detail = if !available {
        "Eta host 已连接，但 CPA gateway 尚未就绪".to_string()
    } else if connections.is_empty() {
        "Eta gateway 已就绪，但尚未连接模型账号".to_string()
    } else if models.is_empty() {
        "Eta 已连接账号，但尚未发现可用模型".to_string()
    } else if problem_count > 0 {
        format!("外部 Eta gateway 可用；{account_status}")
    } else {
        "外部 Eta gateway 正常；模型目录与额度由 Eta 透传".to_string()
    };
    EtaGatewayView {
        available,
        ready,
        detail,
        account_status,
        quota_summary,
        device_login_supported: connectors.iter().any(|item| item.flow == "oauth_device"),
        connectors,
        connections,
        quota,
        models,
        checked_at,
    }
}

fn parse_eta_connection(connection: &Value) -> Option<EtaConnectionView> {
    let id = connection["id"]
        .as_str()
        .or_else(|| connection["connectionId"].as_str())?
        .trim()
        .to_string();
    if id.is_empty() {
        return None;
    }
    let connector = connection["connector"]
        .as_str()
        .or_else(|| connection["connectorId"].as_str())
        .or_else(|| connection["provider"].as_str())
        .unwrap_or("eta")
        .to_string();
    let status = eta_connection_status(&connection["status"]);
    let detail = connection["detail"]
        .as_str()
        .or_else(|| connection["message"].as_str())
        .or_else(|| connection["statusDetail"].as_str())
        .or_else(|| connection["email"].as_str())
        .unwrap_or_else(|| eta_connection_status_label(&status))
        .to_string();
    let enabled = connection["enabled"].as_bool().unwrap_or(status != "disabled");
    Some(EtaConnectionView {
        name: connection["name"]
            .as_str()
            .or_else(|| connection["label"].as_str())
            .or_else(|| connection["account"].as_str())
            .unwrap_or(&id)
            .to_string(),
        id,
        connector,
        status,
        detail,
        enabled,
    })
}

fn parse_eta_quota(item: &Value) -> Option<EtaQuotaView> {
    let summary = if let Some(summary) = item.as_str() {
        summary.trim().to_string()
    } else if let Some(summary) = item["summary"].as_str().or_else(|| item["label"].as_str()) {
        summary.trim().to_string()
    } else {
        let mut parts = Vec::new();
        for key in ["plan", "remaining", "limit", "used", "unit", "detail"] {
            if let Some(value) = item.get(key).and_then(scalar_text) {
                parts.push(format!("{key}: {value}"));
            }
        }
        parts.join(" · ")
    };
    if summary.is_empty() {
        return None;
    }
    Some(EtaQuotaView {
        connection_id: item["connectionId"].as_str().map(ToOwned::to_owned),
        summary,
    })
}

fn parse_eta_model(model: &Value) -> Option<DiscoveredModel> {
    let id = model["id"]
        .as_str()
        .or_else(|| model["modelId"].as_str())
        .or_else(|| model.as_str())?
        .trim()
        .to_string();
    if id.is_empty() {
        return None;
    }
    let provider = model["provider"]
        .as_str()
        .or_else(|| model["providerId"].as_str())
        .unwrap_or("eta");
    let model_id = if id.starts_with(&format!("{provider}/")) || provider == "eta" {
        id.clone()
    } else {
        format!("{provider}/{id}")
    };
    Some(DiscoveredModel {
        display_name: model["name"].as_str().unwrap_or(&id).to_string(),
        context_window: model["contextWindow"]
            .as_i64()
            .or_else(|| model["context_window"].as_i64()),
        max_tokens: model["maxTokens"].as_i64().or_else(|| model["max_tokens"].as_i64()),
        model_id,
    })
}

fn scalar_text(value: &Value) -> Option<String> {
    if let Some(value) = value.as_str() {
        return Some(value.to_string());
    }
    if let Some(value) = value.as_i64() {
        return Some(value.to_string());
    }
    if let Some(value) = value.as_f64() {
        return Some(value.to_string());
    }
    value.as_bool().map(|value| value.to_string())
}

fn eta_connection_status(value: &Value) -> String {
    let raw = value
        .as_str()
        .or_else(|| value["value"].as_str())
        .or_else(|| value["status"].as_str())
        .or_else(|| value["state"].as_str())
        .unwrap_or("unconnected");
    match raw.to_ascii_lowercase().as_str() {
        "ready" | "connected" | "logged_in" | "succeeded" | "active" | "ok" => "ready",
        "rate_limited" | "quota_exceeded" => "rate_limited",
        "expired" | "auth_expired" | "logged_out" | "invalid" | "needs_login" => "auth_expired",
        "disabled" | "paused" => "disabled",
        _ => "error",
    }
    .to_string()
}

fn eta_connection_status_label(status: &str) -> &'static str {
    match status {
        "ready" => "连接正常",
        "rate_limited" => "额度受限",
        "auth_expired" => "登录失效",
        "disabled" => "已停用",
        _ => "连接异常",
    }
}

async fn sync_eta_gateway_source(db: &DatabaseConnection, gateway: &EtaGatewayView) -> Result<()> {
    let now = Utc::now().naive_utc();
    let status = if gateway.ready {
        "ready"
    } else if gateway.available {
        "unconnected"
    } else {
        "error"
    };
    let existing = operator_model_source::Entity::find()
        .filter(operator_model_source::Column::Kind.is_in(["eta_gateway", "eta_token_plan"]))
        .order_by_asc(operator_model_source::Column::Id)
        .one(db)
        .await?;
    let source = if let Some(existing) = existing {
        operator_model_source::ActiveModel {
            id: Set(existing.id),
            kind: Set("eta_gateway".to_string()),
            name: Set("Eta Token Plan".to_string()),
            base_url: Set("eta://gateway".to_string()),
            api_key_cipher: Set(None),
            secret_suffix: Set(None),
            status: Set(status.to_string()),
            status_detail: Set(gateway.detail.clone()),
            quota_summary: Set(gateway.quota_summary.clone()),
            last_checked_at: Set(Some(now)),
            enabled: Set(gateway.ready),
            imported_from_eta: Set(false),
            device_session_json: Set(None),
            updated_at: Set(now),
            ..Default::default()
        }
        .update(db)
        .await?
    } else {
        operator_model_source::ActiveModel {
            id: Default::default(),
            kind: Set("eta_gateway".to_string()),
            name: Set("Eta Token Plan".to_string()),
            base_url: Set("eta://gateway".to_string()),
            api_key_cipher: Set(None),
            secret_suffix: Set(None),
            status: Set(status.to_string()),
            status_detail: Set(gateway.detail.clone()),
            quota_summary: Set(gateway.quota_summary.clone()),
            last_checked_at: Set(Some(now)),
            enabled: Set(gateway.ready),
            imported_from_eta: Set(false),
            device_session_json: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(db)
        .await?
    };
    let current_default = operator_model::Entity::find()
        .filter(operator_model::Column::IsDefault.eq(true))
        .one(db)
        .await?;
    let preferred_default = current_default
        .as_ref()
        .filter(|model| model.source_id == source.id)
        .map(|model| model.model_id.clone())
        .filter(|model_id| gateway.models.iter().any(|model| &model.model_id == model_id))
        .or_else(|| {
            current_default
                .is_none()
                .then(|| gateway.models.first())
                .flatten()
                .map(|model| model.model_id.clone())
        });
    operator_model::Entity::delete_many()
        .filter(operator_model::Column::SourceId.eq(source.id))
        .exec(db)
        .await?;
    for model in &gateway.models {
        insert_model(
            db,
            source.id,
            ModelInsert {
                model_id: &model.model_id,
                display_name: &model.display_name,
                context_window: model.context_window,
                max_tokens: model.max_tokens,
                discovered: true,
                default_model: preferred_default.as_deref(),
            },
        )
        .await?;
    }
    Ok(())
}

async fn eta_host_call(action: &str, args: Value) -> Result<Value> {
    let config = eta_agent_config().context("未发现可用的 Eta sidecar；需要先启动 Eta")?;
    let mut request = config.endpoint.into_client_request()?;
    request.headers_mut().insert(
        "Authorization",
        HeaderValue::from_str(&format!("Bearer {}", config.token))?,
    );
    let (mut socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .context("连接 Eta sidecar 失败")?;
    let request_id = uuid::Uuid::new_v4().to_string();
    socket
        .send(Message::Text(
            json!({
                "op": "call",
                "target": "llm",
                "action": action,
                "requestId": request_id,
                "args": args
            })
            .to_string()
            .into(),
        ))
        .await?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let message = tokio::time::timeout_at(deadline, socket.next())
            .await
            .context("等待 Eta sidecar 响应超时")?
            .context("Eta sidecar 连接已关闭")??;
        let Message::Text(text) = message else {
            continue;
        };
        let value: Value = serde_json::from_str(text.as_ref()).context("解析 Eta sidecar 响应失败")?;
        if value["type"] == "reply" && value["requestId"] == request_id {
            if value["ok"] == true {
                let _ = socket.close(None).await;
                return Ok(value["result"].clone());
            }
            bail!(
                "Eta sidecar 返回错误：{}",
                value["error"].as_str().unwrap_or("未知错误")
            );
        }
    }
}

async fn eta_host_subscribe(target: &str) -> Result<Value> {
    let config = eta_agent_config().context("未检测到运行中的 Eta host")?;
    let mut request = config.endpoint.into_client_request()?;
    request.headers_mut().insert(
        "Authorization",
        HeaderValue::from_str(&format!("Bearer {}", config.token))?,
    );
    let (mut socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .context("连接 Eta host 失败")?;
    socket
        .send(Message::Text(
            json!({"op": "subscribe", "target": target}).to_string().into(),
        ))
        .await?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let message = tokio::time::timeout_at(deadline, socket.next())
            .await
            .context("等待 Eta llm 状态超时")?
            .context("Eta host 连接已关闭")??;
        let Message::Text(text) = message else {
            continue;
        };
        let value: Value = serde_json::from_str(text.as_ref()).context("解析 Eta llm 状态失败")?;
        if value["type"] == "error" {
            bail!("Eta host 返回错误：{}", value["message"].as_str().unwrap_or("未知错误"));
        }
        if value["type"] == "state" && value["target"] == target {
            let _ = socket.close(None).await;
            return Ok(value["snapshot"].clone());
        }
    }
}

fn parse_login_view(provider: &str, value: Value, default_message: &str) -> EtaLoginView {
    let login = value.get("login").unwrap_or(&value);
    let status = login["status"]
        .as_str()
        .or_else(|| login["state"].as_str())
        .unwrap_or("pending")
        .to_string();
    EtaLoginView {
        id: login["id"].as_str().map(ToOwned::to_owned),
        provider: provider.to_string(),
        status,
        message: login["message"].as_str().unwrap_or(default_message).to_string(),
        device_code: login["user_code"]
            .as_str()
            .or_else(|| login["userCode"].as_str())
            .or_else(|| login["deviceCode"].as_str())
            .map(ToOwned::to_owned),
        verification_url: login["verification_uri"]
            .as_str()
            .or_else(|| login["verificationUri"].as_str())
            .or_else(|| login["verificationUrl"].as_str())
            .map(ToOwned::to_owned),
        session: None,
    }
}

fn models_url(base_url: &str) -> Result<String> {
    let base = base_url.trim_end_matches('/');
    let url = if base.ends_with("/models") {
        base.to_string()
    } else {
        format!("{base}/models")
    };
    ensure_secure_base_url(&url)?;
    Ok(url)
}

fn ensure_secure_base_url(base_url: &str) -> Result<()> {
    let url = Url::parse(base_url).context("模型服务 base URL 无效")?;
    let host = url.host_str().unwrap_or_default();
    let loopback = host == "127.0.0.1" || host == "::1" || host == "localhost";
    ensure!(
        url.scheme() == "https" || (url.scheme() == "http" && loopback),
        "模型服务只允许 HTTPS 或 loopback HTTP"
    );
    Ok(())
}

fn classify_status(error: &anyhow::Error) -> String {
    let text = error.to_string();
    if text.contains("401") || text.contains("403") || text.contains("登录失效") {
        "auth_expired".to_string()
    } else if text.contains("429") || text.contains("请求受限") {
        "rate_limited".to_string()
    } else {
        "error".to_string()
    }
}

pub fn decrypt_source_key(source: &operator_model_source::Model) -> Result<String> {
    let cipher = source.api_key_cipher.as_deref().context("模型服务尚未保存密钥")?;
    SecretStore::load()?.decrypt(cipher)
}

pub fn is_demo() -> bool {
    std::env::var("BILI_EYE_OPERATOR_DEMO").as_deref() == Ok("1")
}

fn demo_eta_gateway_status() -> EtaGatewayView {
    EtaGatewayView {
        available: true,
        ready: true,
        detail: "外部 Eta gateway 正常；Codex 已连接，Grok 登录需要处理".to_string(),
        account_status: "1 个连接正常，1 个需要处理".to_string(),
        quota_summary: "Codex 剩余 78% · Grok 登录失效".to_string(),
        device_login_supported: true,
        connectors: vec![
            EtaConnectorView {
                id: "codex".to_string(),
                name: "Codex".to_string(),
                flow: "oauth_device".to_string(),
            },
            EtaConnectorView {
                id: "xai".to_string(),
                name: "Grok".to_string(),
                flow: "oauth_device".to_string(),
            },
            EtaConnectorView {
                id: "gemini".to_string(),
                name: "Google AI Studio".to_string(),
                flow: "api_key".to_string(),
            },
        ],
        connections: vec![
            EtaConnectionView {
                id: "demo-codex".to_string(),
                connector: "codex".to_string(),
                name: "Codex Pro".to_string(),
                status: "ready".to_string(),
                detail: "订阅有效，设备登录正常".to_string(),
                enabled: true,
            },
            EtaConnectionView {
                id: "demo-grok".to_string(),
                connector: "xai".to_string(),
                name: "Grok".to_string(),
                status: "auth_expired".to_string(),
                detail: "登录已失效，需要在 Eta gateway 重新登录".to_string(),
                enabled: false,
            },
        ],
        quota: vec![
            EtaQuotaView {
                connection_id: Some("demo-codex".to_string()),
                summary: "Codex 剩余 78%".to_string(),
            },
            EtaQuotaView {
                connection_id: Some("demo-grok".to_string()),
                summary: "Grok 登录失效".to_string(),
            },
        ],
        models: vec![
            DiscoveredModel {
                model_id: "openai/gpt-5.2-codex".to_string(),
                display_name: "GPT-5.2 Codex".to_string(),
                context_window: Some(272_000),
                max_tokens: Some(16_000),
            },
            DiscoveredModel {
                model_id: "xai/grok-4".to_string(),
                display_name: "Grok 4".to_string(),
                context_window: Some(256_000),
                max_tokens: Some(16_000),
            },
            DiscoveredModel {
                model_id: "gemini/gemini-2.5-pro".to_string(),
                display_name: "Gemini 2.5 Pro".to_string(),
                context_window: Some(1_000_000),
                max_tokens: Some(32_000),
            },
        ],
        checked_at: Some(Utc::now().to_rfc3339()),
    }
}

fn demo_discovery(preset: &ModelPreset, manual_model: &str) -> DiscoverResponse {
    let models = match preset.key.as_str() {
        "eta_gateway" => vec!["openai/gpt-5.2-codex", "xai/grok-4"],
        "deepseek" => vec!["deepseek-chat", "deepseek-reasoner"],
        "moonshot_cn" | "moonshot_intl" => vec!["moonshot-v1-8k", "kimi-k2"],
        "google_ai" => vec!["gemini-2.5-pro", "gemini-2.5-flash"],
        "glm_cn" | "glm_global" => vec!["glm-4.5", "glm-4.5-air"],
        "opencode_zen" => vec!["codex-mini", "qwen3-coder"],
        _ if !manual_model.is_empty() => vec![manual_model],
        _ => vec!["default-model"],
    };
    DiscoverResponse {
        success: true,
        status: "ready".to_string(),
        message: format!("演示连接成功，发现 {} 个模型", models.len()),
        models: models
            .into_iter()
            .map(|model_id| DiscoveredModel {
                model_id: model_id.to_string(),
                display_name: model_id.replace('-', " "),
                context_window: Some(128_000),
                max_tokens: Some(16_384),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_cover_required_sources() {
        let keys = presets().into_iter().map(|preset| preset.key).collect::<Vec<_>>();
        for required in [
            "eta_gateway",
            "deepseek",
            "moonshot_cn",
            "moonshot_intl",
            "openrouter",
            "kimi_coding",
            "glm_cn",
            "glm_global",
            "google_ai",
            "opencode_zen",
            "custom_openai",
        ] {
            assert!(keys.iter().any(|key| key == required), "missing {required}");
        }
        assert!(!keys.iter().any(|key| key == "codex"));
        assert!(!keys.iter().any(|key| key == "grok"));
    }

    #[test]
    fn eta_snapshot_exposes_typed_account_and_model_status() {
        let view = parse_eta_gateway_snapshot(
            &json!({
                "sections": {
                    "accounts": {
                        "ready": true,
                        "connectors": [{
                            "id": "codex",
                            "name": "Codex",
                            "flow": "oauth_device"
                        }],
                        "connections": [{
                            "id": "connection-1",
                            "connector": "codex",
                            "name": "Codex Pro",
                            "status": "ready",
                            "enabled": true
                        }]
                    },
                    "models": [{
                        "provider": "openai",
                        "id": "gpt-5.2-codex",
                        "name": "GPT-5.2 Codex",
                        "contextWindow": 272000,
                        "maxTokens": 16000
                    }],
                    "quota": [{
                        "connectionId": "connection-1",
                        "plan": "Pro",
                        "remaining": 78,
                        "unit": "%"
                    }]
                }
            }),
            Some("2026-12-09T00:00:00Z".to_string()),
        );
        assert!(view.available);
        assert!(view.ready);
        assert_eq!(view.connections.len(), 1);
        assert_eq!(view.models[0].model_id, "openai/gpt-5.2-codex");
        assert!(view.quota_summary.contains("remaining"));
        assert!(!serde_json::to_string(&view).unwrap().contains("apiKey"));
    }

    #[test]
    fn disconnected_eta_snapshot_is_not_selectable() {
        let view = parse_eta_gateway_snapshot(
            &json!({
                "sections": {
                    "accounts": {
                        "ready": false,
                        "connectors": [],
                        "connections": []
                    },
                    "models": [],
                    "quota": []
                }
            }),
            None,
        );
        assert!(!view.available);
        assert!(!view.ready);
        assert_eq!(view.account_status, "未连接模型账号");
    }

    #[test]
    fn eta_login_view_does_not_echo_gateway_secrets() {
        let view = parse_login_view(
            "codex",
            json!({
                "login": {
                    "id": "login-1",
                    "status": "pending",
                    "userCode": "ABCD-EFGH",
                    "access_token": "secret-token-must-not-leak"
                }
            }),
            "等待登录",
        );
        let serialized = serde_json::to_string(&view).unwrap();
        assert_eq!(view.id.as_deref(), Some("login-1"));
        assert_eq!(view.device_code.as_deref(), Some("ABCD-EFGH"));
        assert!(!serialized.contains("secret-token-must-not-leak"));
    }

    #[test]
    fn models_url_rejects_insecure_remote_http() {
        assert!(models_url("https://api.example.com/v1").is_ok());
        assert!(models_url("http://127.0.0.1:59844/v1").is_ok());
        assert!(models_url("http://api.example.com/v1").is_err());
    }

    #[test]
    fn model_normalization_deduplicates() {
        let models = normalize_models(&["a/b".to_string(), "a/b".to_string(), String::new()]);
        assert_eq!(models, vec![("a/b".to_string(), "b".to_string())]);
    }

    #[test]
    fn source_view_never_serializes_encrypted_key() {
        let now = Utc::now().naive_utc();
        let source = operator_model_source::Model {
            id: 1,
            kind: "deepseek".to_string(),
            name: "DeepSeek".to_string(),
            base_url: "https://api.deepseek.com/v1".to_string(),
            api_key_cipher: Some("cipher-that-must-not-leak".to_string()),
            secret_suffix: Some("9876".to_string()),
            status: "ready".to_string(),
            status_detail: "ok".to_string(),
            quota_summary: "按量".to_string(),
            last_checked_at: None,
            enabled: true,
            imported_from_eta: false,
            device_session_json: None,
            created_at: now,
            updated_at: now,
        };
        let view = serde_json::to_string(&source_view(&source, &[])).unwrap();
        assert!(!view.contains("cipher-that-must-not-leak"));
        assert!(view.contains("••••9876"));
    }
}
