use std::path::PathBuf;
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
    pub detail: String,
    pub device_login_supported: bool,
    pub base_url: Option<String>,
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

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EtaLoginView {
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
            "eta_token_plan",
            "Eta Token Plan",
            "recommended",
            "Eta 自有网关，一个密钥使用多个模型",
            "eta",
            "eta",
            "",
            "",
        ),
        (
            "codex",
            "Codex",
            "subscription",
            "使用 Eta 的 Codex 订阅设备码登录",
            "oauth",
            "code",
            "http://127.0.0.1:59844/v1",
            "",
        ),
        (
            "grok",
            "Grok",
            "subscription",
            "使用 Eta 的 Grok 订阅设备码登录",
            "oauth",
            "sparkles",
            "http://127.0.0.1:59844/v1",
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
    let sources = operator_model_source::Entity::find()
        .order_by_asc(operator_model_source::Column::Id)
        .all(db)
        .await?;
    let models = operator_model::Entity::find()
        .order_by_asc(operator_model::Column::Id)
        .all(db)
        .await?;
    let default_model = resolve_default_model(db).await?;
    Ok(ModelCatalogView {
        sources: sources.iter().map(|source| source_view(source, &models)).collect(),
        presets: presets(),
        default_model: default_model.as_ref().map(selection_view),
        eta_gateway: eta_gateway_status().await,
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
    if preset.auth_mode == "oauth" {
        return Ok(DiscoverResponse {
            success: false,
            status: "auth_expired".to_string(),
            message: "订阅来源需要先通过 Eta sidecar 完成设备码登录".to_string(),
            models: Vec::new(),
        });
    }
    if preset.auth_mode == "eta" && !eta_gateway_status().await.available {
        return Ok(DiscoverResponse {
            success: false,
            status: "unconnected".to_string(),
            message: "Eta 网关未运行；请先启动 Eta sidecar 或导入本机 provider".to_string(),
            models: Vec::new(),
        });
    }
    if is_demo() {
        return Ok(demo_discovery(&preset, &req.model_id));
    }
    ensure_secure_base_url(&base_url)?;
    let api_key = req.api_key.unwrap_or_else(|| {
        if preset.auth_mode == "eta" {
            eta_gateway_api_key().unwrap_or_default()
        } else {
            String::new()
        }
    });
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
    ensure_secure_base_url(&req.base_url)?;
    let models = normalize_models(&req.models);
    ensure!(
        !models.is_empty() || preset.auth_mode == "oauth" || preset.auth_mode == "eta",
        "至少添加一个模型 ID"
    );
    let now = Utc::now().naive_utc();
    let effective_api_key = req.api_key.clone().filter(|key| !key.trim().is_empty()).or_else(|| {
        matches!(preset.auth_mode.as_str(), "eta" | "oauth")
            .then(eta_gateway_api_key)
            .flatten()
    });
    let encrypted = effective_api_key
        .as_deref()
        .map(|key| SecretStore::load()?.encrypt(key.trim()))
        .transpose()?;
    let oauth_without_session = preset.auth_mode == "oauth" && req.device_session.is_none();
    let (status, detail, enabled) = if is_demo() {
        ("ready".to_string(), "演示连接正常".to_string(), true)
    } else if preset.auth_mode == "eta" && !eta_gateway_status().await.available {
        ("unconnected".to_string(), "Eta 网关不可用".to_string(), false)
    } else if oauth_without_session {
        (
            "auth_expired".to_string(),
            "需要 Eta sidecar 设备码登录".to_string(),
            false,
        )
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

pub async fn import_eta_providers(db: &DatabaseConnection) -> Result<Vec<ModelSourceView>> {
    let value: Value =
        serde_json::from_str(&std::fs::read_to_string(eta_config_path()).context("读取 Eta provider 配置失败")?)
            .context("解析 Eta provider 配置失败")?;
    let providers = value["providers"]
        .as_array()
        .context("Eta provider 配置缺少 providers")?;
    let store = SecretStore::load()?;
    let now = Utc::now().naive_utc();
    let mut imported = Vec::new();
    for provider in providers {
        let provider_id = provider["id"].as_str().unwrap_or("eta-provider");
        let name = provider["name"].as_str().unwrap_or(provider_id);
        let base_url = provider["baseUrl"].as_str().unwrap_or_default();
        let api_key = provider["apiKey"].as_str().unwrap_or_default();
        if base_url.is_empty() || api_key.is_empty() {
            continue;
        }
        let existing = operator_model_source::Entity::find()
            .filter(operator_model_source::Column::BaseUrl.eq(base_url))
            .filter(operator_model_source::Column::ImportedFromEta.eq(true))
            .one(db)
            .await?;
        let source = if let Some(existing) = existing {
            existing
        } else {
            let (cipher, suffix) = store.encrypt(api_key)?;
            operator_model_source::ActiveModel {
                id: Default::default(),
                kind: Set("custom_openai".to_string()),
                name: Set(format!("Eta · {name}")),
                base_url: Set(base_url.trim_end_matches('/').to_string()),
                api_key_cipher: Set(Some(cipher)),
                secret_suffix: Set(Some(suffix)),
                status: Set("ready".to_string()),
                status_detail: Set("已从本机 Eta provider 导入".to_string()),
                quota_summary: Set("Eta provider".to_string()),
                last_checked_at: Set(None),
                enabled: Set(true),
                imported_from_eta: Set(true),
                device_session_json: Set(None),
                created_at: Set(now),
                updated_at: Set(now),
            }
            .insert(db)
            .await?
        };
        if let Some(models) = provider["models"].as_array() {
            for model in models {
                let Some(model_id) = model["id"].as_str().or_else(|| model.as_str()) else {
                    continue;
                };
                let display_name = model["name"].as_str().unwrap_or(model_id);
                insert_model(
                    db,
                    source.id,
                    ModelInsert {
                        model_id,
                        display_name,
                        context_window: model["contextWindow"].as_i64(),
                        max_tokens: model["maxTokens"].as_i64(),
                        discovered: true,
                        default_model: None,
                    },
                )
                .await?;
            }
        }
        imported.push(source_detail(db, source.id).await?);
    }
    Ok(imported)
}

pub async fn login_start(db: &DatabaseConnection, source_id: i64) -> Result<EtaLoginView> {
    let source = operator_model_source::Entity::find_by_id(source_id)
        .one(db)
        .await?
        .with_context(|| format!("模型服务 {source_id} 不存在"))?;
    ensure!(
        matches!(source.kind.as_str(), "codex" | "grok"),
        "该来源不支持设备码登录"
    );
    ensure!(!is_demo(), "演示环境未连接 Eta sidecar，无法发起设备码登录");
    let provider = source.kind.clone();
    let value = eta_host_call("loginStart", json!({"provider": provider})).await?;
    operator_model_source::ActiveModel {
        id: Set(source.id),
        device_session_json: Set(Some(value.clone())),
        status: Set("needs_login".to_string()),
        status_detail: Set("等待完成设备码登录".to_string()),
        updated_at: Set(Utc::now().naive_utc()),
        ..Default::default()
    }
    .update(db)
    .await?;
    Ok(parse_login_view(&provider, value, "等待登录"))
}

pub async fn login_poll(db: &DatabaseConnection, source_id: i64) -> Result<EtaLoginView> {
    let source = operator_model_source::Entity::find_by_id(source_id)
        .one(db)
        .await?
        .with_context(|| format!("模型服务 {source_id} 不存在"))?;
    ensure!(!is_demo(), "演示环境未连接 Eta sidecar，无法检查设备码登录");
    let provider = source.kind.clone();
    let session = source.device_session_json.clone().unwrap_or_else(|| json!({}));
    let value = eta_host_call("loginPoll", json!({"provider": provider, "session": session})).await?;
    let view = parse_login_view(&provider, value.clone(), "检查登录状态");
    if view.status == "complete" {
        operator_model_source::ActiveModel {
            id: Set(source.id),
            status: Set("ready".to_string()),
            status_detail: Set("设备码登录完成".to_string()),
            enabled: Set(true),
            updated_at: Set(Utc::now().naive_utc()),
            ..Default::default()
        }
        .update(db)
        .await?;
    }
    Ok(view)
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
    let Some(config) = eta_gateway_config() else {
        return EtaGatewayView {
            available: false,
            detail: "未发现 Eta 本地网关配置".to_string(),
            device_login_supported: false,
            base_url: None,
        };
    };
    if is_demo() {
        return EtaGatewayView {
            available: false,
            detail: "演示环境未连接 Eta 网关".to_string(),
            device_login_supported: false,
            base_url: Some(config.base_url),
        };
    }
    let client = reqwest::Client::builder().timeout(Duration::from_secs(2)).build();
    let Ok(client) = client else {
        return EtaGatewayView {
            available: false,
            detail: "无法创建 Eta 网关检查客户端".to_string(),
            device_login_supported: false,
            base_url: Some(config.base_url),
        };
    };
    let mut request = client.get(format!("{}/v1/models", config.base_url));
    if let Some(api_key) = config.api_key {
        request = request.bearer_auth(api_key);
    }
    match request.send().await {
        Ok(response) => EtaGatewayView {
            available: response.status().is_success(),
            detail: if response.status().is_success() {
                "Eta 本地网关可用".to_string()
            } else {
                format!("Eta 网关返回 HTTP {}", response.status().as_u16())
            },
            device_login_supported: eta_agent_config().is_some(),
            base_url: Some(config.base_url),
        },
        Err(error) => EtaGatewayView {
            available: false,
            detail: format!("Eta 本地网关不可达：{error}"),
            device_login_supported: eta_agent_config().is_some(),
            base_url: Some(config.base_url),
        },
    }
}

struct EtaGatewayConfig {
    base_url: String,
    api_key: Option<String>,
}

fn eta_gateway_config() -> Option<EtaGatewayConfig> {
    let raw = std::fs::read_to_string(dirs::home_dir()?.join(".eta").join("llm").join("config.yaml")).ok()?;
    let mut host = None;
    let mut port = None;
    let mut api_key = None;
    let mut in_api_keys = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed == "api-keys:" {
            in_api_keys = true;
            continue;
        }
        if in_api_keys {
            if let Some(value) = trimmed.strip_prefix("- ") {
                api_key = Some(value.trim().to_string());
                in_api_keys = false;
            } else if !trimmed.is_empty() {
                in_api_keys = false;
            }
        }
        if let Some(value) = trimmed.strip_prefix("host:") {
            host = Some(value.trim().trim_matches('"').to_string());
        }
        if let Some(value) = trimmed.strip_prefix("port:") {
            port = Some(value.trim().parse::<u16>().ok()?);
        }
    }
    Some(EtaGatewayConfig {
        base_url: format!("http://{}:{}", host?, port?),
        api_key,
    })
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

fn parse_login_view(provider: &str, value: Value, default_message: &str) -> EtaLoginView {
    let status = value["status"]
        .as_str()
        .or_else(|| value["state"].as_str())
        .unwrap_or("pending")
        .to_string();
    EtaLoginView {
        provider: provider.to_string(),
        status,
        message: value["message"].as_str().unwrap_or(default_message).to_string(),
        device_code: value["user_code"]
            .as_str()
            .or_else(|| value["deviceCode"].as_str())
            .map(ToOwned::to_owned),
        verification_url: value["verification_uri"]
            .as_str()
            .or_else(|| value["verificationUrl"].as_str())
            .map(ToOwned::to_owned),
        session: Some(value),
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

pub fn eta_gateway_api_key() -> Option<String> {
    eta_gateway_config()?.api_key
}

fn eta_config_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".eta")
        .join("config.json")
}

pub fn is_demo() -> bool {
    std::env::var("BILI_EYE_OPERATOR_DEMO").as_deref() == Ok("1")
}

fn demo_discovery(preset: &ModelPreset, manual_model: &str) -> DiscoverResponse {
    let models = match preset.key.as_str() {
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
            "eta_token_plan",
            "codex",
            "grok",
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
