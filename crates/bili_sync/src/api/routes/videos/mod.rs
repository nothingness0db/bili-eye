use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use anyhow::{Context, Result};
use axum::extract::{Extension, Path, Query};
use axum::routing::{get, post};
use axum::{Json, Router};
use bili_sync_entity::*;
use chrono::NaiveDateTime;
use sea_orm::ActiveValue::Set;
use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, IntoActiveModel, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, QueryTrait, Select, TransactionTrait, TryIntoModel,
};

use crate::adapter::{VideoSource as _, VideoSourceEnum};
use crate::api::error::InnerApiError;
use crate::api::helper::{update_page_download_status, update_video_download_status};
use crate::api::request::{
    ResetFilteredVideoStatusRequest, ResetVideoStatusRequest, ScanDeletedVideosRequest,
    UpdateFilteredVideoStatusRequest, UpdateVideoStatusRequest, VideosRequest,
};
use crate::api::response::{
    ClearAndResetVideoStatusResponse, PageInfo, ResetFilteredVideosResponse, ResetVideoResponse,
    ScanDeletedVideosResponse, SimplePageInfo, SimpleVideoInfo, UpdateFilteredVideoStatusResponse,
    UpdateVideoStatusResponse, VideoInfo, VideoResponse, VideosResponse,
};
use crate::api::wrapper::{ApiError, ApiResponse, ValidatedJson};
use crate::bilibili::BiliClient;
use crate::config::VersionedConfig;
use crate::task::DownloadTaskManager;
use crate::utils::status::{PageStatus, VideoStatus};
use crate::workflow::detect_deleted_videos;
use crate::workflow_dynamic::ensure_mixin_key;

mod playback;
pub(super) use playback::stream_router;

/// 防连点：同一时刻只允许一个手动删除检测任务
static SCAN_DEAD_LOCK: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

/// 删除检测任务的实时进度（供看板展示）
#[derive(Clone)]
pub struct ScanTaskProgress {
    /// idle / queued / running
    pub state: String,
    pub current: usize,
    pub total: usize,
    /// 当前正在检测的源名（running 时有效）
    pub current_source: String,
    /// 当前源内差集已确认数（0 表示未开始或已确认完）
    pub confirm_current: usize,
    /// 当前源内差集待确认总数
    pub confirm_total: usize,
}

impl Default for ScanTaskProgress {
    fn default() -> Self {
        Self {
            state: "idle".to_string(),
            current: 0,
            total: 0,
            current_source: String::new(),
            confirm_current: 0,
            confirm_total: 0,
        }
    }
}

static SCAN_TASK_PROGRESS: LazyLock<parking_lot::RwLock<ScanTaskProgress>> =
    LazyLock::new(|| parking_lot::RwLock::new(ScanTaskProgress::default()));

/// 读取删除检测进度（看板轮询用）
pub fn read_scan_task_progress() -> ScanTaskProgress {
    SCAN_TASK_PROGRESS.read().clone()
}

/// 上报源内差集确认进度（workflow::detect_deleted_videos 调用）
pub fn update_scan_confirm_progress(current: usize, total: usize) {
    let mut progress = SCAN_TASK_PROGRESS.write();
    progress.confirm_current = current;
    progress.confirm_total = total;
}

pub(super) fn router() -> Router {
    Router::new()
        .route("/videos", get(get_videos))
        .route("/videos/{id}", get(get_video))
        .route("/videos/{id}/playback", post(playback::create_playback))
        .route("/videos/scan-deleted", post(scan_deleted_videos))
        .route(
            "/videos/{id}/clear-and-reset-status",
            post(clear_and_reset_video_status),
        )
        .route("/videos/{id}/reset-status", post(reset_video_status))
        .route("/videos/{id}/update-status", post(update_video_status))
        .route("/videos/reset-status", post(reset_filtered_video_status))
        .route("/videos/update-status", post(update_filtered_video_status))
}

fn apply_created_at_filter(
    mut query: Select<video::Entity>,
    created_from: Option<NaiveDateTime>,
    created_to: Option<NaiveDateTime>,
) -> Select<video::Entity> {
    if let Some(created_from) = created_from {
        query = query.filter(
            Expr::cust_with_expr("datetime(?, 'localtime')", Expr::col(video::Column::CreatedAt))
                .gte(created_from.format("%Y-%m-%d %H:%M:%S").to_string()),
        );
    }
    if let Some(created_to) = created_to {
        query = query.filter(
            Expr::cust_with_expr("datetime(?, 'localtime')", Expr::col(video::Column::CreatedAt))
                .lte(created_to.format("%Y-%m-%d %H:%M:%S").to_string()),
        );
    }
    query
}

/// 各来源拥有独立的本地 ID 空间。同一 BV 在其他来源的副本以及空外键不受影响。
/// 将排除条件放在查询中，避免额外请求和大量隐藏来源导致的绑定参数上限。
fn apply_source_visibility(mut query: Select<video::Entity>) -> Select<video::Entity> {
    for (column, hidden) in [
        (
            video::Column::SubmissionId,
            submission::Entity::find()
                .select_only()
                .column(submission::Column::Id)
                .filter(submission::Column::Hidden.eq(true))
                .into_query(),
        ),
        (
            video::Column::CollectionId,
            collection::Entity::find()
                .select_only()
                .column(collection::Column::Id)
                .filter(collection::Column::Hidden.eq(true))
                .into_query(),
        ),
        (
            video::Column::FavoriteId,
            favorite::Entity::find()
                .select_only()
                .column(favorite::Column::Id)
                .filter(favorite::Column::Hidden.eq(true))
                .into_query(),
        ),
        (
            video::Column::WatchLaterId,
            watch_later::Entity::find()
                .select_only()
                .column(watch_later::Column::Id)
                .filter(watch_later::Column::Hidden.eq(true))
                .into_query(),
        ),
    ] {
        query = query.filter(column.is_null().or(column.not_in_subquery(hidden)));
    }
    query
}

/// 列出视频的基本信息，支持根据视频来源筛选、名称查找和分页
pub async fn get_videos(
    Extension(db): Extension<DatabaseConnection>,
    Query(params): Query<VideosRequest>,
) -> Result<ApiResponse<VideosResponse>, ApiError> {
    let (page, page_size) = video_pagination(params.page, params.page_size)?;
    let mut query = video::Entity::find();
    for (field, column) in [
        (params.collection, video::Column::CollectionId),
        (params.favorite, video::Column::FavoriteId),
        (params.submission, video::Column::SubmissionId),
        (params.watch_later, video::Column::WatchLaterId),
    ] {
        if let Some(id) = field {
            query = query.filter(column.eq(id));
        }
    }
    if let Some(query_word) = params.query {
        query = query.filter(
            video::Column::Name
                .contains(&query_word)
                .or(video::Column::Bvid.contains(query_word)),
        );
    }
    if let Some(status_filter) = params.status_filter {
        query = query.filter(status_filter.to_video_query());
    }
    if let Some(validation_filter) = params.validation_filter {
        query = query.filter(validation_filter.to_video_query());
    }
    query = apply_created_at_filter(query, params.created_from, params.created_to);
    query = apply_source_visibility(query);
    let total_count = query.clone().count(&db).await?;
    Ok(ApiResponse::ok(VideosResponse {
        videos: query
            .order_by_desc(video::Column::Id)
            .into_partial_model::<VideoInfo>()
            .paginate(&db, page_size)
            .fetch_page(page)
            .await?,
        total_count,
    }))
}

fn video_pagination(page: Option<u64>, page_size: Option<u64>) -> Result<(u64, u64), ApiError> {
    let page = page.unwrap_or(0);
    let page_size = page_size.unwrap_or(10);
    if !(1..=100).contains(&page_size) {
        return Err(InnerApiError::BadRequest("page_size must be between 1 and 100".to_string()).into());
    }
    if page
        .checked_mul(page_size)
        .is_none_or(|offset| offset > i64::MAX as u64)
    {
        return Err(InnerApiError::BadRequest("page offset is too large".to_string()).into());
    }
    Ok((page, page_size))
}

pub async fn get_video(
    Path(id): Path<i32>,
    Extension(db): Extension<DatabaseConnection>,
) -> Result<ApiResponse<VideoResponse>, ApiError> {
    let (video_info, pages_info) = tokio::try_join!(
        video::Entity::find_by_id(id).into_partial_model::<VideoInfo>().one(&db),
        page::Entity::find()
            .filter(page::Column::VideoId.eq(id))
            .order_by_asc(page::Column::Cid)
            .into_partial_model::<PageInfo>()
            .all(&db)
    )?;
    let Some(video_info) = video_info else {
        return Err(InnerApiError::NotFound(id).into());
    };
    Ok(ApiResponse::ok(VideoResponse {
        video: video_info,
        pages: pages_info,
    }))
}

/// 手动指定的源逐个检查，不受周期同步的启用开关限制；省略选择时只检查启用源。
/// 投稿源与合集源分别按各自的 id 选择，两者可以同时参与同一轮检测；
/// 只要显式指定了其中一类，另一类就不会被默认展开成全部启用源。
async fn scan_sources_for_selection(
    db: &DatabaseConnection,
    submission_ids: Option<&[i32]>,
    collection_ids: Option<&[i32]>,
) -> Result<Vec<VideoSourceEnum>, ApiError> {
    let explicit = submission_ids.is_some() || collection_ids.is_some();
    let mut sources = Vec::new();
    let submissions = match submission_ids {
        Some(ids) => {
            let ids = checked_selection(ids, "投稿源")?;
            let sources = submission::Entity::find()
                .filter(submission::Column::Id.is_in(ids.iter().copied()))
                .order_by_asc(submission::Column::Id)
                .all(db)
                .await?;
            if sources.len() != ids.len() {
                return Err(InnerApiError::BadRequest("部分所选投稿源已不存在，请刷新后重新选择".to_string()).into());
            }
            sources
        }
        None if explicit => Vec::new(),
        None => {
            submission::Entity::find()
                .filter(submission::Column::Enabled.eq(true))
                .order_by_asc(submission::Column::Id)
                .all(db)
                .await?
        }
    };
    sources.extend(submissions.into_iter().map(VideoSourceEnum::from));
    let collections = match collection_ids {
        Some(ids) => {
            let ids = checked_selection(ids, "合集源")?;
            let sources = collection::Entity::find()
                .filter(collection::Column::Id.is_in(ids.iter().copied()))
                .order_by_asc(collection::Column::Id)
                .all(db)
                .await?;
            if sources.len() != ids.len() {
                return Err(InnerApiError::BadRequest("部分所选合集源已不存在，请刷新后重新选择".to_string()).into());
            }
            sources
        }
        None if explicit => Vec::new(),
        None => {
            collection::Entity::find()
                .filter(collection::Column::Enabled.eq(true))
                .order_by_asc(collection::Column::Id)
                .all(db)
                .await?
        }
    };
    sources.extend(collections.into_iter().map(VideoSourceEnum::from));
    if sources.is_empty() {
        return Err(InnerApiError::BadRequest("没有可检查的视频源".to_string()).into());
    }
    Ok(sources)
}

fn checked_selection(ids: &[i32], kind: &str) -> Result<HashSet<i32>, ApiError> {
    let ids = ids.iter().copied().collect::<HashSet<_>>();
    if ids.is_empty() {
        return Err(InnerApiError::BadRequest(format!("请至少选择一个{}", kind)).into());
    }
    Ok(ids)
}

/// 执行删除检测：等待当前视频任务结束后逐源检查，风控时提前终止本轮。
/// 自动触发遵守不可见视频复查预算；调用方需持有 SCAN_DEAD_LOCK 防止并发。
pub(crate) async fn execute_delete_scan(
    sources: Vec<VideoSourceEnum>,
    bili_client: Arc<BiliClient>,
    connection: DatabaseConnection,
    automatic: bool,
) {
    let trigger = if automatic { "自动" } else { "手动" };
    let planned = sources.len();
    // 独立初始化 wbi 签名密钥（启动后未跑过定时任务时全局密钥可能尚未初始化）
    {
        let config = VersionedConfig::get().read();
        if let Err(e) = ensure_mixin_key(&bili_client, &config.credential).await {
            warn!("删除检测初始化 wbi 签名密钥失败，本轮停止：{:#}", e);
            *SCAN_TASK_PROGRESS.write() = ScanTaskProgress::default();
            return;
        }
    }
    let _task_guard = DownloadTaskManager::get().wait_and_acquire().await;
    *SCAN_TASK_PROGRESS.write() = ScanTaskProgress {
        state: "running".to_string(),
        current: 0,
        total: planned,
        ..Default::default()
    };
    let config = VersionedConfig::get().read();
    let (mut scanned, mut deleted, mut restored) = (0, 0, 0);
    for (idx, video_source) in sources.into_iter().enumerate() {
        {
            let mut progress = SCAN_TASK_PROGRESS.write();
            progress.current = idx + 1;
            progress.current_source = video_source.display_name().to_string();
        }
        match detect_deleted_videos(
            &video_source,
            &bili_client,
            &config.credential,
            &connection,
            config.try_upower_anyway,
            automatic,
        )
        .await
        {
            Ok((d, r)) => {
                scanned += 1;
                deleted += d;
                restored += r;
            }
            Err(e) => {
                if e.downcast_ref::<crate::bilibili::BiliError>()
                    .is_some_and(|error| error.is_risk_control_related())
                {
                    warn!(
                        "检查「{}」视频状态触发风控，本轮停止：{:#}",
                        video_source.display_name(),
                        e
                    );
                    break;
                }
                warn!("检查「{}」视频状态失败：{:#}", video_source.display_name(), e);
            }
        }
    }
    info!(
        "{}删除检测完成：扫描 {} 个视频源，新标记删除 {} 个，恢复有效 {} 个",
        trigger, scanned, deleted, restored
    );
    *SCAN_TASK_PROGRESS.write() = ScanTaskProgress::default();
}

/// 手动检查视频删除与失效状态，不影响本地文件。
/// 提交后立即返回，任务排队等当前视频任务结束后在后台执行，结果见日志页。
pub async fn scan_deleted_videos(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili_client): Extension<Arc<BiliClient>>,
    Json(request): Json<ScanDeletedVideosRequest>,
) -> Result<ApiResponse<ScanDeletedVideosResponse>, ApiError> {
    let sources = scan_sources_for_selection(
        &db,
        request.submission_ids.as_deref(),
        request.collection_ids.as_deref(),
    )
    .await?;
    // 防连点：已有检测在跑（含排队等待中）时直接拒绝。
    let dedup_guard = SCAN_DEAD_LOCK
        .try_lock()
        .map_err(|_| InnerApiError::BadRequest("已有删除检测任务在进行中，请等待完成后再试".to_string()))?;
    let planned = sources.len();
    let connection = db.clone();
    *SCAN_TASK_PROGRESS.write() = ScanTaskProgress {
        state: "queued".to_string(),
        current: 0,
        total: planned,
        ..Default::default()
    };
    // 后台执行：排队等当前视频任务结束后再跑，不与周期任务抢 API 额度
    tokio::spawn(async move {
        execute_delete_scan(sources, bili_client, connection, false).await;
        // dedup_guard 在任务完成后释放，允许下一次触发
        drop(dedup_guard);
    });
    Ok(ApiResponse::ok(ScanDeletedVideosResponse {
        scanned_sources: planned,
        deleted_count: 0,
    }))
}

/// 自动检查删除失效：按配置间隔对所选投稿源周期执行删除检测。
/// 与手动检查共用互斥与看板进度；风控时提前终止本轮，等待下一个间隔。
pub async fn auto_delete_scan_worker(connection: DatabaseConnection, bili_client: Arc<BiliClient>) {
    let mut last_run: Option<tokio::time::Instant> = None;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        let config = VersionedConfig::get().snapshot();
        if config.check().is_err() || !config.auto_delete_scan.enabled {
            continue;
        }
        let interval = std::time::Duration::from_secs(u64::from(config.auto_delete_scan.interval_hours.max(1)) * 3600);
        if last_run.is_some_and(|at| at.elapsed() < interval) {
            continue;
        }
        // 手动检测（或上一轮自动检测）还在排队/执行时本轮跳过
        let Ok(_dedup_guard) = SCAN_DEAD_LOCK.try_lock() else {
            debug!("自动删除检测：已有检测任务在进行中，本轮跳过");
            continue;
        };
        let requested = (!config.auto_delete_scan.submission_ids.is_empty())
            .then_some(config.auto_delete_scan.submission_ids.as_slice());
        let requested_collections = (!config.auto_delete_scan.collection_ids.is_empty())
            .then_some(config.auto_delete_scan.collection_ids.as_slice());
        let Ok(sources) = scan_sources_for_selection(&connection, requested, requested_collections).await else {
            continue;
        };
        if sources.is_empty() {
            continue;
        }
        info!(
            "自动删除检测：到期待检视频源 {} 个，排队等当前视频任务结束",
            sources.len()
        );
        // 运行前先记录时间，保证无论本轮结果如何都按完整间隔等待
        last_run = Some(tokio::time::Instant::now());
        *SCAN_TASK_PROGRESS.write() = ScanTaskProgress {
            state: "queued".to_string(),
            current: 0,
            total: sources.len(),
            ..Default::default()
        };
        execute_delete_scan(sources, bili_client.clone(), connection.clone(), true).await;
        // _dedup_guard 在本轮结束后释放
    }
}

pub async fn reset_video_status(
    Path(id): Path<i32>,
    Extension(db): Extension<DatabaseConnection>,
    Json(request): Json<ResetVideoStatusRequest>,
) -> Result<ApiResponse<ResetVideoResponse>, ApiError> {
    let (video_info, mut pages_info) = tokio::try_join!(
        video::Entity::find_by_id(id).into_partial_model::<VideoInfo>().one(&db),
        page::Entity::find()
            .filter(page::Column::VideoId.eq(id))
            .order_by_asc(page::Column::Cid)
            .into_partial_model::<PageInfo>()
            .all(&db)
    )?;
    let Some(mut video_info) = video_info else {
        return Err(InnerApiError::NotFound(id).into());
    };
    let resetted_pages_info: Vec<&mut PageInfo> = pages_info
        .iter_mut()
        .filter_map(|page_info| {
            let mut page_status = PageStatus::from(page_info.download_status);
            if (request.force && page_status.force_reset_failed()) || page_status.reset_failed() {
                page_info.download_status = page_status.into();
                Some(page_info)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let mut video_status = VideoStatus::from(video_info.download_status);
    let mut video_resetted = (request.force && video_status.force_reset_failed()) || video_status.reset_failed();
    if !resetted_pages_info.is_empty() {
        video_status.set(4, 0); //  将“分页下载”重置为 0
        video_resetted = true;
    }
    let resetted_videos_info = if video_resetted {
        video_info.download_status = video_status.into();
        vec![&video_info]
    } else {
        vec![]
    };
    let resetted = !resetted_videos_info.is_empty() || !resetted_pages_info.is_empty();
    if resetted {
        let txn = db.begin().await?;
        if !resetted_videos_info.is_empty() {
            // 只可能有 1 个元素，所以不用 batch
            update_video_download_status::<VideoInfo>(&txn, &resetted_videos_info, None).await?;
        }
        if !resetted_pages_info.is_empty() {
            update_page_download_status::<PageInfo>(&txn, &resetted_pages_info, Some(500)).await?;
        }
        txn.commit().await?;
    }
    Ok(ApiResponse::ok(ResetVideoResponse {
        resetted,
        video: video_info,
        pages: pages_info,
    }))
}

pub async fn clear_and_reset_video_status(
    Path(id): Path<i32>,
    Extension(db): Extension<DatabaseConnection>,
) -> Result<ApiResponse<ClearAndResetVideoStatusResponse>, ApiError> {
    let guard = DownloadTaskManager::get().wait_and_acquire().await;
    clear_and_reset_video_status_locked(id, &db, guard).await
}

async fn clear_and_reset_video_status_locked(
    id: i32,
    db: &DatabaseConnection,
    _guard: tokio::sync::OwnedMutexGuard<()>,
) -> Result<ApiResponse<ClearAndResetVideoStatusResponse>, ApiError> {
    // 锁内重新读取，避免正在下载的旧 model 在清除后写回分页与完成状态。
    let video_info = video::Entity::find_by_id(id).one(db).await?;
    let Some(video_info) = video_info else {
        return Err(InnerApiError::NotFound(id).into());
    };
    let txn = db.begin().await?;
    let mut video_info = video_info.into_active_model();
    video_info.single_page = Set(None);
    video_info.download_status = Set(0);
    video_info.valid = Set(true);
    let video_info = video_info.update(&txn).await?;
    page::Entity::delete_many()
        .filter(page::Column::VideoId.eq(id))
        .exec(&txn)
        .await?;
    txn.commit().await?;
    let video_info = video_info.try_into_model()?;
    let warning = if video_info.path.is_empty() {
        None
    } else {
        tokio::fs::remove_dir_all(&video_info.path)
            .await
            .context(format!("删除本地路径「{}」失败", video_info.path))
            .err()
            .map(|e| format!("{:#}", e))
    };
    Ok(ApiResponse::ok(ClearAndResetVideoStatusResponse {
        warning,
        video: VideoInfo {
            id: video_info.id,
            bvid: video_info.bvid,
            name: video_info.name,
            upper_name: video_info.upper_name,
            cover: video_info.cover,
            valid: video_info.valid,
            deleted_at: video_info.deleted_at,
            availability_retry_code: None,
            should_download: video_info.should_download,
            download_status: video_info.download_status,
            collection_id: video_info.collection_id,
            favorite_id: video_info.favorite_id,
            submission_id: video_info.submission_id,
            watch_later_id: video_info.watch_later_id,
        },
    }))
}

pub async fn reset_filtered_video_status(
    Extension(db): Extension<DatabaseConnection>,
    Json(request): Json<ResetFilteredVideoStatusRequest>,
) -> Result<ApiResponse<ResetFilteredVideosResponse>, ApiError> {
    let mut query = video::Entity::find();
    for (field, column) in [
        (request.collection, video::Column::CollectionId),
        (request.favorite, video::Column::FavoriteId),
        (request.submission, video::Column::SubmissionId),
        (request.watch_later, video::Column::WatchLaterId),
    ] {
        if let Some(id) = field {
            query = query.filter(column.eq(id));
        }
    }
    if let Some(query_word) = request.query {
        query = query.filter(
            video::Column::Name
                .contains(&query_word)
                .or(video::Column::Bvid.contains(query_word)),
        );
    }
    if let Some(status_filter) = request.status_filter {
        query = query.filter(status_filter.to_video_query());
    }
    if let Some(validation_filter) = request.validation_filter {
        query = query.filter(validation_filter.to_video_query());
    }
    query = apply_created_at_filter(query, request.created_from, request.created_to);
    query = apply_source_visibility(query);
    let all_videos = query.into_partial_model::<SimpleVideoInfo>().all(&db).await?;
    let all_pages = page::Entity::find()
        .filter(page::Column::VideoId.is_in(all_videos.iter().map(|v| v.id)))
        .into_partial_model::<SimplePageInfo>()
        .all(&db)
        .await?;
    let resetted_pages_info = all_pages
        .into_iter()
        .filter_map(|mut page_info| {
            let mut page_status = PageStatus::from(page_info.download_status);
            if (request.force && page_status.force_reset_failed()) || page_status.reset_failed() {
                page_info.download_status = page_status.into();
                Some(page_info)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let video_ids_with_resetted_pages: HashSet<i32> = resetted_pages_info.iter().map(|page| page.video_id).collect();
    let resetted_videos_info = all_videos
        .into_iter()
        .filter_map(|mut video_info| {
            let mut video_status = VideoStatus::from(video_info.download_status);
            let mut video_resetted =
                (request.force && video_status.force_reset_failed()) || video_status.reset_failed();
            if video_ids_with_resetted_pages.contains(&video_info.id) {
                video_status.set(4, 0); // 将"分页下载"重置为 0
                video_resetted = true;
            }
            if video_resetted {
                video_info.download_status = video_status.into();
                Some(video_info)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let has_video_updates = !resetted_videos_info.is_empty();
    let has_page_updates = !resetted_pages_info.is_empty();
    if has_video_updates || has_page_updates {
        let txn = db.begin().await?;
        if has_video_updates {
            update_video_download_status(&txn, &resetted_videos_info, Some(500)).await?;
        }
        if has_page_updates {
            update_page_download_status(&txn, &resetted_pages_info, Some(500)).await?;
        }
        txn.commit().await?;
    }
    Ok(ApiResponse::ok(ResetFilteredVideosResponse {
        resetted: has_video_updates || has_page_updates,
        resetted_videos_count: resetted_videos_info.len(),
        resetted_pages_count: resetted_pages_info.len(),
    }))
}

pub async fn update_video_status(
    Path(id): Path<i32>,
    Extension(db): Extension<DatabaseConnection>,
    ValidatedJson(request): ValidatedJson<UpdateVideoStatusRequest>,
) -> Result<ApiResponse<UpdateVideoStatusResponse>, ApiError> {
    if request
        .page_updates
        .iter()
        .flat_map(|page| page.updates.iter())
        .any(|update| update.status_index >= 5)
    {
        return Err(InnerApiError::BadRequest("分页下载状态只有 5 项".to_string()).into());
    }
    let (video_info, mut pages_info) = tokio::try_join!(
        video::Entity::find_by_id(id).into_partial_model::<VideoInfo>().one(&db),
        page::Entity::find()
            .filter(page::Column::VideoId.eq(id))
            .order_by_asc(page::Column::Cid)
            .into_partial_model::<PageInfo>()
            .all(&db)
    )?;
    let Some(mut video_info) = video_info else {
        return Err(InnerApiError::NotFound(id).into());
    };
    let mut video_status = VideoStatus::from(video_info.download_status);
    for update in &request.video_updates {
        video_status.set(update.status_index, update.status_value);
    }
    video_info.download_status = video_status.into();
    let mut updated_pages_info = Vec::new();
    let mut page_id_map = pages_info
        .iter_mut()
        .map(|page| (page.id, page))
        .collect::<std::collections::HashMap<_, _>>();
    for page_update in &request.page_updates {
        if let Some(page_info) = page_id_map.remove(&page_update.page_id) {
            let mut page_status = PageStatus::from(page_info.download_status);
            for update in &page_update.updates {
                page_status.set(update.status_index, update.status_value);
            }
            page_info.download_status = page_status.into();
            updated_pages_info.push(page_info);
        }
    }
    let has_video_updates = !request.video_updates.is_empty();
    let has_page_updates = !updated_pages_info.is_empty();
    if has_video_updates || has_page_updates {
        let txn = db.begin().await?;
        if has_video_updates {
            update_video_download_status::<VideoInfo>(&txn, &[&video_info], None).await?;
        }
        if has_page_updates {
            update_page_download_status::<PageInfo>(&txn, &updated_pages_info, None).await?;
        }
        txn.commit().await?;
    }
    Ok(ApiResponse::ok(UpdateVideoStatusResponse {
        success: has_video_updates || has_page_updates,
        video: video_info,
        pages: pages_info,
    }))
}

pub async fn update_filtered_video_status(
    Extension(db): Extension<DatabaseConnection>,
    ValidatedJson(request): ValidatedJson<UpdateFilteredVideoStatusRequest>,
) -> Result<ApiResponse<UpdateFilteredVideoStatusResponse>, ApiError> {
    if request.page_updates.iter().any(|update| update.status_index >= 5) {
        return Err(InnerApiError::BadRequest("分页下载状态只有 5 项".to_string()).into());
    }
    let mut query = video::Entity::find();
    for (field, column) in [
        (request.collection, video::Column::CollectionId),
        (request.favorite, video::Column::FavoriteId),
        (request.submission, video::Column::SubmissionId),
        (request.watch_later, video::Column::WatchLaterId),
    ] {
        if let Some(id) = field {
            query = query.filter(column.eq(id));
        }
    }
    if let Some(query_word) = request.query {
        query = query.filter(
            video::Column::Name
                .contains(&query_word)
                .or(video::Column::Bvid.contains(query_word)),
        );
    }
    if let Some(status_filter) = request.status_filter {
        query = query.filter(status_filter.to_video_query());
    }
    if let Some(validation_filter) = request.validation_filter {
        query = query.filter(validation_filter.to_video_query());
    }
    query = apply_created_at_filter(query, request.created_from, request.created_to);
    query = apply_source_visibility(query);
    let mut all_videos = query.into_partial_model::<SimpleVideoInfo>().all(&db).await?;
    let mut all_pages = page::Entity::find()
        .filter(page::Column::VideoId.is_in(all_videos.iter().map(|v| v.id)))
        .into_partial_model::<SimplePageInfo>()
        .all(&db)
        .await?;
    for video_info in all_videos.iter_mut() {
        let mut video_status = VideoStatus::from(video_info.download_status);
        for update in &request.video_updates {
            video_status.set(update.status_index, update.status_value);
        }
        video_info.download_status = video_status.into();
    }
    for page_info in all_pages.iter_mut() {
        let mut page_status = PageStatus::from(page_info.download_status);
        for update in &request.page_updates {
            page_status.set(update.status_index, update.status_value);
        }
        page_info.download_status = page_status.into();
    }
    let has_video_updates = !all_videos.is_empty();
    let has_page_updates = !all_pages.is_empty();
    if has_video_updates || has_page_updates {
        let txn = db.begin().await?;
        if has_video_updates {
            update_video_download_status(&txn, &all_videos, Some(500)).await?;
        }
        if has_page_updates {
            update_page_download_status(&txn, &all_pages, Some(500)).await?;
        }
        txn.commit().await?;
    }
    Ok(ApiResponse::ok(UpdateFilteredVideoStatusResponse {
        success: has_video_updates || has_page_updates,
        updated_videos_count: all_videos.len(),
        updated_pages_count: all_pages.len(),
    }))
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse;
    use bili_sync_migration::{Migrator, MigratorTrait};
    use sea_orm::Database;

    use super::*;

    async fn reset_fixture(video_status: u32, page_statuses: &[u32]) -> Result<DatabaseConnection> {
        let db = Database::connect("sqlite::memory:").await?;
        Migrator::up(&db, None).await?;
        let mut model = video::Model {
            bvid: "BVreset".into(),
            download_status: video_status,
            single_page: Some(false),
            ..Default::default()
        }
        .into_active_model();
        model.id = Set(1);
        model.insert(&db).await?;
        for (index, status) in page_statuses.iter().enumerate() {
            let mut model = page::Model {
                video_id: 1,
                cid: index as i64 + 1,
                pid: index as i32 + 1,
                download_status: *status,
                ..Default::default()
            }
            .into_active_model();
            model.id = Set(index as i32 + 1);
            model.insert(&db).await?;
        }
        Ok(db)
    }

    #[tokio::test]
    async fn reset_returns_every_page_including_unchanged_completed_pages() -> Result<()> {
        let mut complete = PageStatus::default();
        for task in 0..5 {
            complete.set(task, 7);
        }
        let complete: u32 = complete.into();
        // 第一组只有一页失败；第二组只有父任务失败。两种情况都要保留完整分页。
        for (video_status, page_statuses, expected) in [
            (0, vec![complete, 1, complete], vec![complete, 0, complete]),
            (1, vec![complete, complete], vec![complete, complete]),
        ] {
            let db = reset_fixture(video_status, &page_statuses).await?;
            let response = reset_video_status(
                Path(1),
                Extension(db.clone()),
                Json(ResetVideoStatusRequest { force: false }),
            )
            .await
            .unwrap_or_else(|_| panic!("reset should succeed"))
            .into_response();
            assert_eq!(response.status(), axum::http::StatusCode::OK);
            let json: serde_json::Value =
                serde_json::from_slice(&axum::body::to_bytes(response.into_body(), 8192).await?)?;
            assert_eq!(json["data"]["resetted"], true);
            assert_eq!(json["data"]["pages"].as_array().unwrap().len(), expected.len());
            for (index, status) in expected.iter().enumerate() {
                assert_eq!(json["data"]["pages"][index]["id"], index + 1);
                // API 序列化把状态转换成分段数组；数据库保留原始 bitfield。
                let segments: [u32; 5] = PageStatus::from(*status).into();
                assert_eq!(
                    json["data"]["pages"][index]["download_status"],
                    serde_json::to_value(segments)?
                );
                assert_eq!(
                    page::Entity::find_by_id(index as i32 + 1)
                        .one(&db)
                        .await?
                        .unwrap()
                        .download_status,
                    *status
                );
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn clear_reset_waits_for_downloader_then_reads_and_clears_its_final_models() -> Result<()> {
        let db = reset_fixture(0, &[0]).await?;
        let dir = async_tempfile::TempDir::new().await?;
        let old_path = dir.dir_path().join("old");
        let final_path = dir.dir_path().join("downloaded");
        tokio::fs::create_dir_all(&old_path).await?;
        tokio::fs::create_dir_all(&final_path).await?;
        let file = final_path.join("video.mp4");
        tokio::fs::write(&file, b"finished download").await?;
        let running = Arc::new(tokio::sync::Mutex::new(()));
        let download_guard = running.clone().lock_owned().await;
        let mut model = video::Entity::find_by_id(1)
            .one(&db)
            .await?
            .unwrap()
            .into_active_model();
        model.path = Set(old_path.to_string_lossy().into_owned());
        model.update(&db).await?;
        let task_db = db.clone();
        let (queued_tx, queued_rx) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            queued_tx.send(()).unwrap();
            let guard = running.lock_owned().await;
            clear_and_reset_video_status_locked(1, &task_db, guard).await
        });
        queued_rx.await?;
        assert!(!task.is_finished());
        assert_eq!(page::Entity::find().count(&db).await?, 1);
        assert!(file.exists());
        // 模拟下载器持锁期间最后写回的路径、分页与完成状态。
        let mut model = video::Entity::find_by_id(1)
            .one(&db)
            .await?
            .unwrap()
            .into_active_model();
        model.path = Set(final_path.to_string_lossy().into_owned());
        model.download_status = Set((1 << 31) | 0x7fff);
        model.update(&db).await?;
        let mut model = page::Entity::find_by_id(1).one(&db).await?.unwrap().into_active_model();
        model.path = Set(Some(file.to_string_lossy().into_owned()));
        model.download_status = Set((1 << 31) | 0x7fff);
        crate::utils::model::update_pages_model(vec![model], &db).await?;
        drop(download_guard);
        let response = task.await?.unwrap_or_else(|_| panic!("clear reset should succeed"));
        assert_eq!(response.into_response().status(), axum::http::StatusCode::OK);
        assert_eq!(page::Entity::find().count(&db).await?, 0);
        let model = video::Entity::find_by_id(1).one(&db).await?.unwrap();
        assert_eq!(model.download_status, 0);
        assert_eq!(model.single_page, None);
        assert!(!final_path.exists());
        assert!(old_path.exists(), "must reread the final path after waiting");
        Ok(())
    }

    #[tokio::test]
    async fn invalid_video_pagination_is_rejected_before_querying_database() -> Result<()> {
        let db = Database::connect("sqlite::memory:").await?;
        for query in [
            "page=0&page_size=0",
            "page_size=101",
            "page=18446744073709551615&page_size=20",
        ] {
            let params: VideosRequest = serde_urlencoded::from_str(query)?;
            let response = get_videos(Extension(db.clone()), Query(params))
                .await
                .err()
                .expect("invalid pagination must return a client error")
                .into_response();
            assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);
        }
        assert_eq!(video_pagination(Some(2), None).ok(), Some((2, 10)));
        assert_eq!(video_pagination(None, Some(20)).ok(), Some((0, 20)));
        Ok(())
    }

    #[tokio::test]
    async fn manual_scan_honors_exact_selection_without_enabling_paused_sources() -> Result<()> {
        let db = Database::connect("sqlite::memory:").await?;
        Migrator::up(&db, None).await?;
        for (id, enabled) in [(1, true), (2, false)] {
            submission::ActiveModel {
                id: Set(id),
                upper_id: Set(i64::from(id)),
                upper_name: Set(format!("source-{id}")),
                path: Set(format!("/test/source-{id}")),
                created_at: Set(String::new()),
                latest_row_at: Set(chrono::Utc::now().naive_utc()),
                use_dynamic_api: Set(false),
                enabled: Set(enabled),
                rule: Set(None),
                filter_option: Set(None),
                hidden: Set(false),
                save_options: Set(None),
            }
            .insert(&db)
            .await?;
        }
        let paused = scan_sources_for_selection(&db, Some(&[2]), None)
            .await
            .unwrap_or_else(|_| panic!("explicitly selected paused sources must be checked"));
        assert_eq!(names_of(&paused), vec!["「source-2」投稿".to_string()]);
        assert!(!submission::Entity::find_by_id(2).one(&db).await?.unwrap().enabled);
        let default = scan_sources_for_selection(&db, None, None)
            .await
            .unwrap_or_else(|_| panic!("default selection should include enabled sources"));
        assert_eq!(names_of(&default), vec!["「source-1」投稿".to_string()]);
        let selected = scan_sources_for_selection(&db, Some(&[2, 1, 2]), None)
            .await
            .unwrap_or_else(|_| panic!("duplicate source IDs should be deduplicated"));
        assert_eq!(
            names_of(&selected),
            vec!["「source-1」投稿".to_string(), "「source-2」投稿".to_string()]
        );
        let error = scan_sources_for_selection(&db, Some(&[1, 999]), None)
            .await
            .err()
            .expect("stale selections must not silently run a partial scan");
        assert_eq!(error.into_response().status(), axum::http::StatusCode::BAD_REQUEST);
        Ok(())
    }

    fn names_of(sources: &[VideoSourceEnum]) -> Vec<String> {
        sources.iter().map(|s| s.display_name().to_string()).collect()
    }

    #[tokio::test]
    async fn collection_sources_join_deleted_scan_selection() -> Result<()> {
        let db = Database::connect("sqlite::memory:").await?;
        Migrator::up(&db, None).await?;
        for (id, enabled) in [(1, true), (2, false)] {
            collection::ActiveModel {
                id: Set(id),
                s_id: Set(i64::from(id)),
                m_id: Set(100),
                name: Set(format!("合集-{id}")),
                r#type: Set(2),
                path: Set(format!("/test/collection-{id}")),
                enabled: Set(enabled),
                ..Default::default()
            }
            .insert(&db)
            .await?;
        }
        submission::ActiveModel {
            id: Set(1),
            upper_id: Set(1),
            upper_name: Set("source-1".into()),
            path: Set("/test/source-1".into()),
            created_at: Set(String::new()),
            latest_row_at: Set(chrono::Utc::now().naive_utc()),
            use_dynamic_api: Set(false),
            enabled: Set(true),
            rule: Set(None),
            filter_option: Set(None),
            hidden: Set(false),
            save_options: Set(None),
        }
        .insert(&db)
        .await?;
        // 显式只选投稿源时不应顺带启用全部合集源
        let submissions_only = scan_sources_for_selection(&db, Some(&[1]), None)
            .await
            .unwrap_or_else(|_| panic!("explicit submission selection should succeed"));
        assert!(
            submissions_only
                .iter()
                .all(|s| !matches!(s, VideoSourceEnum::Collection(_)))
        );

        // 显式选择合集源时必须能拿到暂停中的合集，且不会被启用
        let selected = scan_sources_for_selection(&db, None, Some(&[2]))
            .await
            .unwrap_or_else(|_| panic!("explicitly selected paused collections must be checked"));
        assert_eq!(names_of(&selected), vec!["合集「合集-2」".to_string()]);
        assert!(!collection::Entity::find_by_id(2).one(&db).await?.unwrap().enabled);

        // 省略选择时投稿与合集都只取启用源
        let default = scan_sources_for_selection(&db, None, None)
            .await
            .unwrap_or_else(|_| panic!("default selection should include enabled sources"));
        assert!(
            default
                .iter()
                .any(|s| matches!(s, VideoSourceEnum::Collection(c) if c.id == 1))
        );
        Ok(())
    }

    #[tokio::test]
    async fn empty_scan_selection_is_rejected_before_reading_sources_or_scheduling() -> Result<()> {
        // 无表的数据库：清空选择必须直接拒绝，不能落入“检查全部”的路径。
        let db = Database::connect("sqlite::memory:").await?;
        let result = scan_deleted_videos(
            Extension(db),
            Extension(Arc::new(BiliClient::new())),
            Json(ScanDeletedVideosRequest {
                submission_ids: Some(vec![]),
                collection_ids: None,
            }),
        )
        .await;
        let response = match result {
            Err(error) => error.into_response(),
            Ok(_) => panic!("empty selection must not schedule a scan"),
        };
        assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);
        Ok(())
    }

    async fn insert_hidden_visibility_video(
        db: &DatabaseConnection,
        id: i32,
        source_id: i32,
        source_type: &str,
        download_status: u32,
    ) -> Result<()> {
        let mut model = video::Model {
            bvid: if id >= 6 {
                "BVhidden1".into()
            } else {
                format!("BVhidden{id}")
            },
            upper_id: 100,
            upper_name: "same-upper".to_string(),
            name: format!("video-{id}"),
            download_status,
            ..Default::default()
        }
        .into_active_model();
        model.id = Set(id);
        match source_type {
            "submission" => model.submission_id = Set(Some(source_id)),
            "favorite" => model.favorite_id = Set(Some(source_id)),
            "collection" => model.collection_id = Set(Some(source_id)),
            "watch_later" => model.watch_later_id = Set(Some(source_id)),
            _ => panic!("unknown source type"),
        }
        model.insert(db).await?;
        Ok(())
    }

    async fn video_list_json(db: &DatabaseConnection, request: VideosRequest) -> Result<serde_json::Value> {
        let response = get_videos(Extension(db.clone()), Query(request))
            .await
            .unwrap_or_else(|_| panic!("video list should load"))
            .into_response();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        Ok(serde_json::from_slice(
            &axum::body::to_bytes(response.into_body(), 16384).await?,
        )?)
    }

    fn unfiltered_videos_request() -> VideosRequest {
        VideosRequest {
            collection: None,
            favorite: None,
            submission: None,
            watch_later: None,
            query: None,
            status_filter: None,
            validation_filter: None,
            created_from: None,
            created_to: None,
            page: None,
            page_size: None,
        }
    }

    #[tokio::test]
    async fn video_list_tracks_visibility_rechecks() -> Result<()> {
        let db = Database::connect("sqlite::memory:").await?;
        Migrator::up(&db, None).await?;
        video::Model {
            id: 1,
            bvid: "BVtest".into(),
            valid: true,
            ..Default::default()
        }
        .into_active_model()
        .insert(&db)
        .await?;
        for (code, message, expected) in [
            (62012, "稿件已删除", None),
            (62012, "62012", Some(62012)),
            (62012, "当前稿件up主设置为仅自见", Some(62012)),
            (-404, "作者设置为不可见", Some(-404)),
            (62002, "稿件不可见", Some(62002)),
        ] {
            let error = crate::bilibili::BiliError::ErrorResponse {
                code,
                message: Some(message.into()),
                response: "{}".into(),
            };
            crate::video_stats::record_video_unavailable("BVtest", &error, &db).await?;
            let json = video_list_json(&db, unfiltered_videos_request()).await?;
            let video = &json["data"]["videos"][0];
            assert_eq!(video["valid"], false);
            assert_eq!(serde_json::Value::is_null(&video["deleted_at"]), expected.is_some());
            assert_eq!(video["availability_retry_code"], serde_json::json!(expected));
        }
        Ok(())
    }

    #[tokio::test]
    async fn hidden_sources_are_excluded_from_video_lists_counts_and_batch_operations() -> Result<()> {
        let db = Database::connect("sqlite::memory:").await?;
        Migrator::up(&db, None).await?;
        for (id, name, hidden) in [(1, "visible", false), (2, "hidden", true)] {
            submission::ActiveModel {
                id: Set(id),
                upper_id: Set(100 + i64::from(id)),
                upper_name: Set(name.to_string()),
                path: Set(format!("/test/{name}")),
                created_at: Set(String::new()),
                latest_row_at: Set(chrono::Utc::now().naive_utc()),
                use_dynamic_api: Set(false),
                enabled: Set(true),
                rule: Set(None),
                filter_option: Set(None),
                hidden: Set(hidden),
                save_options: Set(None),
            }
            .insert(&db)
            .await?;
        }
        // The same numeric source id and BV id can occur in each independent source namespace.
        collection::ActiveModel {
            id: Set(2),
            s_id: Set(73),
            m_id: Set(100),
            name: Set("hidden-collection".into()),
            r#type: Set(2),
            path: Set("/test/collection".into()),
            hidden: Set(true),
            ..Default::default()
        }
        .insert(&db)
        .await?;
        favorite::ActiveModel {
            id: Set(2),
            f_id: Set(73),
            name: Set("hidden-favorite".into()),
            path: Set("/test/favorite".into()),
            hidden: Set(true),
            ..Default::default()
        }
        .insert(&db)
        .await?;
        watch_later::ActiveModel {
            id: Set(2),
            path: Set("/test/later".into()),
            hidden: Set(true),
            ..Default::default()
        }
        .insert(&db)
        .await?;
        insert_hidden_visibility_video(&db, 1, 1, "submission", 0).await?;
        insert_hidden_visibility_video(&db, 2, 2, "submission", 0).await?;
        insert_hidden_visibility_video(&db, 3, 1, "favorite", 0).await?;
        insert_hidden_visibility_video(&db, 4, 1, "collection", 0).await?;
        insert_hidden_visibility_video(&db, 5, 1, "watch_later", 0).await?;
        insert_hidden_visibility_video(&db, 6, 2, "collection", 0).await?;
        insert_hidden_visibility_video(&db, 7, 2, "favorite", 0).await?;
        insert_hidden_visibility_video(&db, 8, 2, "watch_later", 0).await?;

        let json = video_list_json(&db, unfiltered_videos_request()).await?;
        assert_eq!(json["data"]["total_count"], 4);
        let ids = json["data"]["videos"]
            .as_array()
            .unwrap()
            .iter()
            .map(|video| video["id"].as_i64().unwrap())
            .collect::<HashSet<_>>();
        assert_eq!(ids, HashSet::from([1, 3, 4, 5]));

        let mut matching_bv = unfiltered_videos_request();
        matching_bv.query = Some("BVhidden1".into());
        let json = video_list_json(&db, matching_bv).await?;
        assert_eq!(json["data"]["total_count"], 1);
        assert_eq!(json["data"]["videos"][0]["id"], 1);
        let mut selected_collection = unfiltered_videos_request();
        selected_collection.collection = Some(2);
        assert_eq!(
            video_list_json(&db, selected_collection).await?["data"]["total_count"],
            0
        );
        let mut hidden_only = unfiltered_videos_request();
        hidden_only.submission = Some(2);
        let json = video_list_json(&db, hidden_only).await?;
        assert_eq!(json["data"]["total_count"], 0);
        assert!(json["data"]["videos"].as_array().unwrap().is_empty());

        let response = update_filtered_video_status(
            Extension(db.clone()),
            ValidatedJson(UpdateFilteredVideoStatusRequest {
                collection: None,
                favorite: None,
                submission: None,
                watch_later: None,
                query: None,
                status_filter: None,
                validation_filter: None,
                created_from: None,
                created_to: None,
                video_updates: vec![crate::api::request::StatusUpdate {
                    status_index: 0,
                    status_value: 1,
                }],
                page_updates: vec![],
            }),
        )
        .await
        .unwrap_or_else(|_| panic!("batch update should succeed"))
        .into_response();
        let json: serde_json::Value = serde_json::from_slice(&axum::body::to_bytes(response.into_body(), 8192).await?)?;
        assert_eq!(json["data"]["updated_videos_count"], 4);
        for id in [2, 6, 7, 8] {
            let mut hidden_video = video::Entity::find_by_id(id)
                .one(&db)
                .await?
                .unwrap()
                .into_active_model();
            assert_eq!(hidden_video.download_status.as_ref(), &0);
            hidden_video.download_status = Set(1);
            hidden_video.update(&db).await?;
        }
        let response = reset_filtered_video_status(
            Extension(db.clone()),
            Json(ResetFilteredVideoStatusRequest {
                collection: None,
                favorite: None,
                submission: None,
                watch_later: None,
                query: None,
                status_filter: None,
                validation_filter: None,
                created_from: None,
                created_to: None,
                force: false,
            }),
        )
        .await
        .unwrap_or_else(|_| panic!("batch reset should succeed"))
        .into_response();
        let json: serde_json::Value = serde_json::from_slice(&axum::body::to_bytes(response.into_body(), 8192).await?)?;
        assert_eq!(json["data"]["resetted_videos_count"], 4);
        for id in [2, 6, 7, 8] {
            assert_eq!(
                video::Entity::find_by_id(id).one(&db).await?.unwrap().download_status,
                1
            );
        }
        let collections = scan_sources_for_selection(&db, None, Some(&[2]))
            .await
            .unwrap_or_else(|_| panic!("hidden collections must remain scannable"));
        assert_eq!(names_of(&collections), vec!["合集「hidden-collection」".to_string()]);

        // 后台删除检测仍能显式选中隐藏投稿源。
        let scan_sources = scan_sources_for_selection(&db, Some(&[2]), None)
            .await
            .unwrap_or_else(|_| panic!("hidden submissions must remain scannable"));
        assert_eq!(names_of(&scan_sources), vec!["「hidden」投稿".to_string()]);

        let mut hidden_submission = submission::Entity::find_by_id(2)
            .one(&db)
            .await?
            .unwrap()
            .into_active_model();
        hidden_submission.hidden = Set(false);
        hidden_submission.update(&db).await?;
        let mut restored_only = unfiltered_videos_request();
        restored_only.submission = Some(2);
        let json = video_list_json(&db, restored_only).await?;
        assert_eq!(json["data"]["total_count"], 1);
        assert_eq!(json["data"]["videos"][0]["id"], 2);
        Ok(())
    }
}
