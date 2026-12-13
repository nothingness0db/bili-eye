use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use bili_sync_entity::{operator_conversation, operator_model, operator_model_source};
use chrono::Utc;
use reqwest::{Method, StatusCode, Url};
use sea_orm::sea_query::OnConflict;
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::operator::secrets::{SecretStore, masked_secret};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPreset {
    pub key: String,
    pub name: String,
    pub group: String,
    pub description: String,
    pub icon: String,
    pub base_url: String,
    pub default_model: String,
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

pub fn presets() -> Vec<ModelPreset> {
    [
        (
            "deepseek",
            "DeepSeek",
            "api_key",
            "通用推理与低成本文本模型",
            "waves",
            "https://api.deepseek.com/v1",
            "deepseek-chat",
        ),
        (
            "moonshot_cn",
            "Moonshot China",
            "api_key",
            "Kimi 国内 API",
            "moon",
            "https://api.moonshot.cn/v1",
            "moonshot-v1-8k",
        ),
        (
            "moonshot_intl",
            "Moonshot International",
            "api_key",
            "Kimi 国际 API",
            "moon-star",
            "https://api.moonshot.ai/v1",
            "moonshot-v1-8k",
        ),
        (
            "openrouter",
            "OpenRouter",
            "api_key",
            "聚合多供应商模型与路由",
            "route",
            "https://openrouter.ai/api/v1",
            "",
        ),
        (
            "kimi_coding",
            "Kimi for Coding",
            "api_key",
            "Kimi 编程订阅兼容接口",
            "code-2",
            "https://api.kimi.com/coding/v1",
            "",
        ),
        (
            "glm_cn",
            "GLM Coding Plan CN",
            "api_key",
            "智谱国内编程套餐",
            "brain",
            "https://open.bigmodel.cn/api/paas/v4",
            "glm-4.5",
        ),
        (
            "glm_global",
            "GLM Coding Plan Global",
            "api_key",
            "Z.ai 国际编程套餐",
            "globe",
            "https://api.z.ai/api/paas/v4",
            "glm-4.5",
        ),
        (
            "google_ai",
            "Google AI Studio",
            "api_key",
            "Gemini OpenAI-compatible 接口",
            "gem",
            "https://generativelanguage.googleapis.com/v1beta/openai",
            "gemini-2.5-pro",
        ),
        (
            "opencode_zen",
            "OpenCode Zen",
            "api_key",
            "OpenCode 多模型编程网关",
            "terminal",
            "https://opencode.ai/zen/v1",
            "",
        ),
        (
            "custom_openai",
            "自定义 OpenAI-compatible",
            "custom",
            "连接任意兼容 Chat Completions 的服务",
            "sliders",
            "",
            "",
        ),
    ]
    .into_iter()
    .map(
        |(key, name, group, description, icon, base_url, default_model)| ModelPreset {
            key: key.to_string(),
            name: name.to_string(),
            group: group.to_string(),
            description: description.to_string(),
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

// 旧版数据库可能包含已下线的服务。只允许当前支持的来源参与查询和模型选择。
fn supported_sources() -> sea_orm::Select<operator_model_source::Entity> {
    operator_model_source::Entity::find()
        .filter(operator_model_source::Column::Kind.is_in(presets().into_iter().map(|p| p.key)))
}

pub async fn catalog(db: &DatabaseConnection) -> Result<ModelCatalogView> {
    let sources = supported_sources()
        .order_by_asc(operator_model_source::Column::Id)
        .all(db)
        .await?;
    let models = operator_model::Entity::find()
        .order_by_asc(operator_model::Column::Id)
        .all(db)
        .await?;
    let default_model = resolve_default_model(db).await?;
    let sources = sources
        .iter()
        .map(|source| source_view(source, &models))
        .collect::<Vec<_>>();
    Ok(ModelCatalogView {
        sources,
        presets: presets(),
        default_model: default_model.as_ref().map(selection_view),
    })
}

pub async fn source_detail(db: &DatabaseConnection, source_id: i64) -> Result<ModelSourceView> {
    let source = supported_sources()
        .filter(operator_model_source::Column::Id.eq(source_id))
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
    let source = supported_sources()
        .filter(operator_model_source::Column::Id.eq(source_id))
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
                message: "API Key 无效，请更新密钥".to_string(),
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
    let source = supported_sources()
        .filter(operator_model_source::Column::Id.eq(source_id))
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
    let source = supported_sources()
        .filter(operator_model_source::Column::Id.eq(source_id))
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
    source_detail(db, source_id).await?;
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
    let source = supported_sources()
        .filter(operator_model_source::Column::Id.eq(source_id))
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
    let source = supported_sources()
        .filter(operator_model_source::Column::Id.eq(source_id))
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
            let source = supported_sources()
                .filter(operator_model_source::Column::Id.eq(source_id))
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
    use sea_orm::{QuerySelect, QueryTrait};
    let enabled_sources = supported_sources()
        .filter(operator_model_source::Column::Enabled.eq(true))
        .select_only()
        .column(operator_model_source::Column::Id)
        .into_query();
    let model = operator_model::Entity::find()
        .filter(operator_model::Column::SourceId.in_subquery(enabled_sources))
        .filter(operator_model::Column::IsDefault.eq(true))
        .filter(operator_model::Column::Enabled.eq(true))
        .one(db)
        .await?;
    let Some(model) = model else {
        return Ok(None);
    };
    let source = supported_sources()
        .filter(operator_model_source::Column::Id.eq(model.source_id))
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
    let source = supported_sources()
        .filter(operator_model_source::Column::Id.eq(source_id))
        .one(db)
        .await?;
    let model = operator_model::Entity::find()
        .filter(operator_model::Column::SourceId.eq(source_id))
        .filter(operator_model::Column::ModelId.eq(model_id))
        .filter(operator_model::Column::Enabled.eq(true))
        .one(db)
        .await?;
    Ok(source.filter(|source| source.enabled).zip(model))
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
        bail!("API Key 无效（HTTP {}）", status.as_u16());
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
    if text.contains("401") || text.contains("403") || text.contains("API Key 无效") {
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

    #[tokio::test]
    async fn retired_sources_are_ignored_without_deleting_history() -> Result<()> {
        use bili_sync_migration::{Migrator, MigratorTrait};
        let db = sea_orm::Database::connect("sqlite::memory:").await?;
        Migrator::up(&db, None).await?;
        let request = CreateSourceRequest {
            preset_key: "custom_openai".into(),
            name: None,
            base_url: "https://example.invalid/v1".into(),
            api_key: None,
            models: vec!["fixture".into()],
            default_model: None,
        };
        let old = create_source(&db, request.clone()).await?;
        operator_model_source::ActiveModel {
            id: Set(old.id),
            kind: Set("eta_gateway".into()),
            ..Default::default()
        }
        .update(&db)
        .await?;
        assert!(resolve_model(&db, Some(old.id), Some("fixture")).await?.is_none());
        assert!(resolve_default_model(&db).await?.is_none());
        let current = create_source(&db, request).await?;
        let view = catalog(&db).await?;
        assert_eq!(view.sources.len(), 1);
        assert_eq!(view.default_model.unwrap().source_id, current.id);
        assert!(
            operator_model_source::Entity::find_by_id(old.id)
                .one(&db)
                .await?
                .is_some()
        );
        Ok(())
    }

    #[test]
    fn presets_cover_required_sources() {
        let keys = presets().into_iter().map(|preset| preset.key).collect::<Vec<_>>();
        for required in [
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
            created_at: now,
            updated_at: now,
        };
        let view = serde_json::to_string(&source_view(&source, &[])).unwrap();
        assert!(!view.contains("cipher-that-must-not-leak"));
        assert!(view.contains("••••9876"));
    }
}
