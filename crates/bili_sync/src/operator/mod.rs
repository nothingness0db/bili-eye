mod analytics;
mod engine;
mod model_services;
mod secrets;
mod sidecar;

use std::sync::Arc;

use axum::extract::{Path, Query};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Extension, Json, Router};
use sea_orm::DatabaseConnection;
use serde::Deserialize;

use crate::api::{ApiError, ApiResponse};
use crate::bilibili::{
    BiliClient, FavoriteFolder, FavoriteResource, OperatorVideoDetail, SearchPage, SearchUser, SearchVideo, frame_path,
};
use crate::operator::analytics::{AnalyticsQuery, ToolEnvelope};
use crate::operator::engine::{
    ApprovalDecisionRequest, BootstrapResponse, ConversationDetail, ConversationSummary, CreateConversationRequest,
    SelectCandidatesRequest, SendMessageRequest,
};
use crate::operator::model_services::{
    AddSourceModelsRequest, CreateSourceRequest, DiscoverRequest, DiscoverResponse, EtaConnectionEnabledRequest,
    EtaConnectionRequest, EtaGatewayView, EtaLoginPollRequest, EtaLoginStartRequest, EtaLoginSubmitRequest,
    EtaLoginView, ModelCatalogView, ModelSelectionView, ModelSourceView, SetConversationModelRequest,
    SetDefaultModelRequest, SetEnabledRequest, UpdateSourceRequest,
};

pub fn router() -> Router {
    Router::new()
        .route("/operator/bootstrap", get(get_bootstrap))
        .route(
            "/operator/conversations",
            get(search_conversations).post(create_conversation),
        )
        .route("/operator/conversations/{id}", get(get_conversation))
        .route("/operator/conversations/{id}/messages", post(send_message))
        .route("/operator/conversations/{id}/model", put(set_conversation_model))
        .route("/operator/conversations/{id}/compact", post(compact_conversation))
        .route("/operator/tasks/{id}/candidates", put(select_candidates))
        .route("/operator/tasks/{id}/run", post(run_task))
        .route("/operator/tasks/{id}/execute", post(execute_task))
        .route("/operator/approvals/{id}/decision", post(decide_approval))
        .route("/operator/tools/{tool}", post(run_tool))
        .route("/operator/search/users", post(search_users))
        .route("/operator/search/videos", post(search_videos))
        .route("/operator/video/detail", post(video_detail))
        .route("/operator/video/frames", post(sample_video_frames))
        .route(
            "/operator/favorites/folders",
            get(list_favorite_folders).post(create_favorite_folder),
        )
        .route("/operator/favorites/folders/{id}/resources", get(favorite_resources))
        .route("/operator/frames/{key}/{file}", get(get_frame))
        .route(
            "/operator/model-services",
            get(get_model_services).post(create_model_source),
        )
        .route("/operator/model-services/discover", post(discover_models))
        .route("/operator/model-services/eta/refresh", post(refresh_eta_gateway))
        .route("/operator/model-services/eta/login/start", post(start_eta_login))
        .route("/operator/model-services/eta/login/status", post(poll_eta_login))
        .route("/operator/model-services/eta/login/submit", post(submit_eta_login))
        .route("/operator/model-services/eta/login/cancel", post(cancel_eta_login))
        .route(
            "/operator/model-services/eta/connections/enabled",
            put(set_eta_connection_enabled),
        )
        .route(
            "/operator/model-services/eta/connections/{id}",
            delete(remove_eta_connection),
        )
        .route(
            "/operator/model-services/{id}",
            get(get_model_source)
                .put(update_model_source)
                .delete(delete_model_source),
        )
        .route("/operator/model-services/{id}/test", post(test_model_source))
        .route("/operator/model-services/{id}/refresh", post(refresh_model_source))
        .route("/operator/model-services/{id}/enabled", put(set_model_source_enabled))
        .route("/operator/model-services/{id}/default-model", post(set_default_model))
        .route("/operator/model-services/{id}/models", put(add_source_models))
}

async fn get_bootstrap(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili): Extension<Arc<BiliClient>>,
) -> Result<ApiResponse<BootstrapResponse>, ApiError> {
    Ok(ApiResponse::ok(engine::bootstrap(&db, &bili).await?))
}

#[derive(Deserialize)]
struct ConversationSearchQuery {
    #[serde(default)]
    q: String,
}

async fn search_conversations(
    Extension(db): Extension<DatabaseConnection>,
    Query(query): Query<ConversationSearchQuery>,
) -> Result<ApiResponse<Vec<ConversationSummary>>, ApiError> {
    Ok(ApiResponse::ok(engine::search_conversations(&db, &query.q).await?))
}

async fn create_conversation(
    Extension(db): Extension<DatabaseConnection>,
    Json(request): Json<CreateConversationRequest>,
) -> Result<ApiResponse<ConversationDetail>, ApiError> {
    Ok(ApiResponse::ok(engine::create_conversation(&db, request).await?))
}

async fn get_conversation(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
) -> Result<ApiResponse<ConversationDetail>, ApiError> {
    Ok(ApiResponse::ok(engine::load_conversation(&db, id).await?))
}

async fn send_message(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili): Extension<Arc<BiliClient>>,
    Path(id): Path<i64>,
    Json(request): Json<SendMessageRequest>,
) -> Result<ApiResponse<ConversationDetail>, ApiError> {
    Ok(ApiResponse::ok(engine::send_message(&db, &bili, id, request).await?))
}

async fn compact_conversation(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
) -> Result<ApiResponse<ConversationDetail>, ApiError> {
    Ok(ApiResponse::ok(engine::compact_conversation(&db, id).await?))
}

async fn select_candidates(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
    Json(request): Json<SelectCandidatesRequest>,
) -> Result<ApiResponse<ConversationDetail>, ApiError> {
    Ok(ApiResponse::ok(engine::select_candidates(&db, id, request).await?))
}

async fn run_task(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili): Extension<Arc<BiliClient>>,
    Path(id): Path<i64>,
) -> Result<ApiResponse<ConversationDetail>, ApiError> {
    Ok(ApiResponse::ok(engine::run_task(&db, &bili, id).await?))
}

async fn execute_task(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili): Extension<Arc<BiliClient>>,
    Path(id): Path<i64>,
) -> Result<ApiResponse<ConversationDetail>, ApiError> {
    Ok(ApiResponse::ok(engine::execute_task(&db, &bili, id).await?))
}

async fn decide_approval(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
    Json(request): Json<ApprovalDecisionRequest>,
) -> Result<ApiResponse<ConversationDetail>, ApiError> {
    Ok(ApiResponse::ok(engine::decide_approval(&db, id, request).await?))
}

async fn run_tool(
    Extension(db): Extension<DatabaseConnection>,
    Path(tool): Path<String>,
    Json(query): Json<AnalyticsQuery>,
) -> Result<ApiResponse<ToolEnvelope>, ApiError> {
    Ok(ApiResponse::ok(engine::execute_tool(&db, &tool, query).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchRequest {
    keyword: String,
    #[serde(default = "default_page")]
    page: u64,
    #[serde(default = "default_page_size")]
    page_size: u64,
}

fn default_page() -> u64 {
    1
}

fn default_page_size() -> u64 {
    20
}

async fn search_users(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili): Extension<Arc<BiliClient>>,
    Json(request): Json<SearchRequest>,
) -> Result<ApiResponse<SearchPage<SearchUser>>, ApiError> {
    Ok(ApiResponse::ok(
        engine::search_users(
            &db,
            &bili,
            request.keyword.trim(),
            request.page,
            request.page_size.clamp(1, 50),
        )
        .await?,
    ))
}

async fn search_videos(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili): Extension<Arc<BiliClient>>,
    Json(request): Json<SearchRequest>,
) -> Result<ApiResponse<SearchPage<SearchVideo>>, ApiError> {
    Ok(ApiResponse::ok(
        engine::search_videos(
            &db,
            &bili,
            request.keyword.trim(),
            request.page,
            request.page_size.clamp(1, 50),
        )
        .await?,
    ))
}

async fn list_favorite_folders(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili): Extension<Arc<BiliClient>>,
) -> Result<ApiResponse<Vec<FavoriteFolder>>, ApiError> {
    Ok(ApiResponse::ok(engine::list_favorite_folders(&db, &bili).await?))
}

#[derive(Deserialize)]
struct CreateFolderRequest {
    name: String,
    #[serde(default)]
    privacy: i64,
}

async fn create_favorite_folder(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili): Extension<Arc<BiliClient>>,
    Json(request): Json<CreateFolderRequest>,
) -> Result<ApiResponse<FavoriteFolder>, ApiError> {
    Ok(ApiResponse::ok(
        engine::create_favorite_folder(&db, &bili, &request.name, request.privacy).await?,
    ))
}

#[derive(Deserialize)]
struct VideoRequest {
    bvid: String,
}

async fn video_detail(
    Extension(bili): Extension<Arc<BiliClient>>,
    Json(request): Json<VideoRequest>,
) -> Result<ApiResponse<OperatorVideoDetail>, ApiError> {
    Ok(ApiResponse::ok(engine::video_detail(&bili, request.bvid.trim()).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SampleFramesRequest {
    bvid: String,
    evidence_key: String,
}

async fn sample_video_frames(
    Extension(bili): Extension<Arc<BiliClient>>,
    Json(request): Json<SampleFramesRequest>,
) -> Result<ApiResponse<Vec<String>>, ApiError> {
    Ok(ApiResponse::ok(
        engine::sample_video_frames(&bili, request.bvid.trim(), request.evidence_key.trim()).await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FavoriteResourcesQuery {
    #[serde(default = "default_page")]
    page: u64,
    #[serde(default = "default_page_size")]
    page_size: u64,
}

async fn favorite_resources(
    Extension(bili): Extension<Arc<BiliClient>>,
    Path(folder_id): Path<i64>,
    Query(query): Query<FavoriteResourcesQuery>,
) -> Result<ApiResponse<Vec<FavoriteResource>>, ApiError> {
    Ok(ApiResponse::ok(
        engine::favorite_resources(&bili, folder_id, query.page, query.page_size.clamp(1, 50)).await?,
    ))
}

async fn get_frame(Path((key, file)): Path<(String, String)>) -> Result<Response, ApiError> {
    let path = frame_path(&key, &file).ok_or_else(|| anyhow::anyhow!("invalid frame path"))?;
    let bytes = tokio::fs::read(path).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "private, max-age=300"),
        ],
        bytes,
    )
        .into_response())
}

async fn get_model_services(
    Extension(db): Extension<DatabaseConnection>,
) -> Result<ApiResponse<ModelCatalogView>, ApiError> {
    Ok(ApiResponse::ok(model_services::catalog(&db).await?))
}

async fn get_model_source(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
) -> Result<ApiResponse<ModelSourceView>, ApiError> {
    Ok(ApiResponse::ok(model_services::source_detail(&db, id).await?))
}

async fn discover_models(Json(request): Json<DiscoverRequest>) -> Result<ApiResponse<DiscoverResponse>, ApiError> {
    Ok(ApiResponse::ok(model_services::discover(request).await?))
}

async fn create_model_source(
    Extension(db): Extension<DatabaseConnection>,
    Json(request): Json<CreateSourceRequest>,
) -> Result<ApiResponse<ModelSourceView>, ApiError> {
    Ok(ApiResponse::ok(model_services::create_source(&db, request).await?))
}

async fn update_model_source(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
    Json(request): Json<UpdateSourceRequest>,
) -> Result<ApiResponse<ModelSourceView>, ApiError> {
    Ok(ApiResponse::ok(model_services::update_source(&db, id, request).await?))
}

async fn test_model_source(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
) -> Result<ApiResponse<DiscoverResponse>, ApiError> {
    Ok(ApiResponse::ok(model_services::test_source(&db, id).await?))
}

async fn refresh_model_source(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
) -> Result<ApiResponse<ModelSourceView>, ApiError> {
    Ok(ApiResponse::ok(model_services::refresh_source(&db, id).await?))
}

async fn set_model_source_enabled(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
    Json(request): Json<SetEnabledRequest>,
) -> Result<ApiResponse<ModelSourceView>, ApiError> {
    Ok(ApiResponse::ok(
        model_services::set_enabled(&db, id, request.enabled).await?,
    ))
}

async fn delete_model_source(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
) -> Result<ApiResponse<bool>, ApiError> {
    Ok(ApiResponse::ok(model_services::delete_source(&db, id).await?))
}

async fn set_default_model(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
    Json(request): Json<SetDefaultModelRequest>,
) -> Result<ApiResponse<ModelSourceView>, ApiError> {
    Ok(ApiResponse::ok(
        model_services::set_default_model(&db, id, request).await?,
    ))
}

async fn add_source_models(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
    Json(request): Json<AddSourceModelsRequest>,
) -> Result<ApiResponse<ModelSourceView>, ApiError> {
    Ok(ApiResponse::ok(
        model_services::add_source_models(&db, id, request).await?,
    ))
}

async fn set_conversation_model(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<i64>,
    Json(request): Json<SetConversationModelRequest>,
) -> Result<ApiResponse<Option<ModelSelectionView>>, ApiError> {
    model_services::set_conversation_model(&db, id, request).await?;
    let conversation = engine::load_conversation(&db, id).await?;
    Ok(ApiResponse::ok(conversation.current_model))
}

async fn refresh_eta_gateway(
    Extension(db): Extension<DatabaseConnection>,
) -> Result<ApiResponse<EtaGatewayView>, ApiError> {
    Ok(ApiResponse::ok(model_services::eta_refresh(&db).await?))
}

async fn start_eta_login(Json(request): Json<EtaLoginStartRequest>) -> Result<ApiResponse<EtaLoginView>, ApiError> {
    Ok(ApiResponse::ok(model_services::eta_login_start(request).await?))
}

async fn poll_eta_login(Json(request): Json<EtaLoginPollRequest>) -> Result<ApiResponse<EtaLoginView>, ApiError> {
    Ok(ApiResponse::ok(model_services::eta_login_poll(request).await?))
}

async fn submit_eta_login(Json(request): Json<EtaLoginSubmitRequest>) -> Result<ApiResponse<EtaLoginView>, ApiError> {
    Ok(ApiResponse::ok(model_services::eta_login_submit(request).await?))
}

async fn cancel_eta_login(Json(request): Json<EtaConnectionRequest>) -> Result<ApiResponse<bool>, ApiError> {
    Ok(ApiResponse::ok(model_services::eta_login_cancel(request).await?))
}

async fn set_eta_connection_enabled(
    Extension(db): Extension<DatabaseConnection>,
    Json(request): Json<EtaConnectionEnabledRequest>,
) -> Result<ApiResponse<EtaGatewayView>, ApiError> {
    Ok(ApiResponse::ok(
        model_services::eta_set_connection_enabled(&db, request).await?,
    ))
}

async fn remove_eta_connection(
    Extension(db): Extension<DatabaseConnection>,
    Path(id): Path<String>,
) -> Result<ApiResponse<EtaGatewayView>, ApiError> {
    Ok(ApiResponse::ok(
        model_services::eta_remove_connection(&db, EtaConnectionRequest { id }).await?,
    ))
}
