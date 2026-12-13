use std::collections::HashSet;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::extract::{Extension, Path, Query};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use bili_sync_entity::rule::Rule;
use bili_sync_entity::*;
use bili_sync_migration::Expr;
use futures::stream::FuturesUnordered;
use futures::{StreamExt, TryStreamExt};
use itertools::Itertools;
use sea_orm::ActiveValue::Set;
use sea_orm::entity::prelude::*;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QuerySelect, QueryTrait, TransactionTrait};

use crate::adapter::{_ActiveModel, VideoSource as _, VideoSourceEnum};
use crate::api::error::InnerApiError;
use crate::api::request::{
    DefaultPathRequest, FullSyncVideoSourceRequest, InsertCollectionRequest, InsertCollectionsRequest,
    InsertFavoriteRequest, InsertSubmissionRequest, ScanUpperCollectionsRequest, UpdateVideoSourceHiddenRequest,
    UpdateVideoSourceRequest,
};
use crate::api::response::{
    FullSyncVideoSourceResponse, InsertCollectionsResponse, ScannedCollection, ScannedCollectionsResponse,
    UpdateVideoSourceResponse, VideoSource, VideoSourceDetail, VideoSourcesDetailsResponse, VideoSourcesResponse,
};
use crate::api::wrapper::{ApiError, ApiResponse, ValidatedJson};
use crate::bilibili::{BiliClient, Collection, CollectionInfo, CollectionItem, FavoriteList, Submission};
use crate::config::{PathSafeTemplate, TEMPLATE, VersionedConfig};
use crate::task::DownloadTaskManager;
use crate::utils::rule::FieldEvaluatable;
use crate::utils::status::{PageStatus, VideoStatus};

pub(super) fn router() -> Router {
    Router::new()
        .route("/video-sources", get(get_video_sources))
        .route("/video-sources/details", get(get_video_sources_details))
        .route(
            "/video-sources/{type}/default-path",
            get(get_video_sources_default_path),
        ) // 仅用于前端获取默认路径
        .route(
            "/video-sources/{type}/{id}",
            put(update_video_source).delete(remove_video_source),
        )
        .route("/video-sources/{type}/{id}/evaluate", post(evaluate_video_source))
        .route("/video-sources/{type}/{id}/full-sync", post(full_sync_video_source))
        .route("/video-sources/favorites", post(insert_favorite))
        .route("/video-sources/collections", post(insert_collection))
        .route("/video-sources/collections/batch", post(insert_collections))
        .route("/video-sources/collections/scan", post(scan_upper_collections))
        .route("/video-sources/submissions", post(insert_submission))
        .route("/video-sources/{type}/{id}/hidden", put(update_video_source_hidden))
}

/// 视频页只返回实际已配置的来源。未配置的「稍后再看」占位符仅用于 /details 的配置表单。
pub async fn get_video_sources(
    Extension(db): Extension<DatabaseConnection>,
) -> Result<ApiResponse<VideoSourcesResponse>, ApiError> {
    let (collections, favorites, submissions, later) = tokio::try_join!(
        collection::Entity::find()
            .select_only()
            .columns([
                collection::Column::Id,
                collection::Column::Name,
                collection::Column::Hidden
            ])
            .into_tuple::<(i32, String, bool)>()
            .all(&db),
        favorite::Entity::find()
            .select_only()
            .columns([favorite::Column::Id, favorite::Column::Name, favorite::Column::Hidden])
            .into_tuple::<(i32, String, bool)>()
            .all(&db),
        submission::Entity::find()
            .select_only()
            .columns([
                submission::Column::Id,
                submission::Column::UpperName,
                submission::Column::Hidden
            ])
            .into_tuple::<(i32, String, bool)>()
            .all(&db),
        watch_later::Entity::find()
            .select_only()
            .column(watch_later::Column::Id)
            .column_as(Expr::value("稍后再看"), "name")
            .column(watch_later::Column::Hidden)
            .into_tuple::<(i32, String, bool)>()
            .all(&db)
    )?;
    let (collection, hidden_collection) = split_visibility(collections);
    let (favorite, hidden_favorite) = split_visibility(favorites);
    let (submission, hidden_submission) = split_visibility(submissions);
    let (watch_later, hidden_watch_later) = split_visibility(later);
    Ok(ApiResponse::ok(VideoSourcesResponse {
        collection,
        favorite,
        submission,
        watch_later,
        hidden_collection,
        hidden_favorite,
        hidden_submission,
        hidden_watch_later,
    }))
}

fn split_visibility(rows: Vec<(i32, String, bool)>) -> (Vec<VideoSource>, Vec<VideoSource>) {
    let (mut visible, mut hidden) = (Vec::new(), Vec::new());
    for (id, name, is_hidden) in rows {
        let target = if is_hidden { &mut hidden } else { &mut visible };
        target.push(VideoSource { id, name });
    }
    (visible, hidden)
}

/// 只更新所选来源的显示标记，不触碰来源开关、同步游标或视频状态。
pub async fn update_video_source_hidden(
    Path((source_type, id)): Path<(String, i32)>,
    Extension(db): Extension<DatabaseConnection>,
    Json(request): Json<UpdateVideoSourceHiddenRequest>,
) -> Result<ApiResponse<bool>, ApiError> {
    let updated = match source_type.as_str() {
        "collections" => {
            collection::Entity::update_many()
                .filter(collection::Column::Id.eq(id))
                .col_expr(collection::Column::Hidden, Expr::value(request.hidden))
                .exec(&db)
                .await?
        }
        "favorites" => {
            favorite::Entity::update_many()
                .filter(favorite::Column::Id.eq(id))
                .col_expr(favorite::Column::Hidden, Expr::value(request.hidden))
                .exec(&db)
                .await?
        }
        "submissions" => {
            submission::Entity::update_many()
                .filter(submission::Column::Id.eq(id))
                .col_expr(submission::Column::Hidden, Expr::value(request.hidden))
                .exec(&db)
                .await?
        }
        "watch_later" => {
            watch_later::Entity::update_many()
                .filter(watch_later::Column::Id.eq(id))
                .col_expr(watch_later::Column::Hidden, Expr::value(request.hidden))
                .exec(&db)
                .await?
        }
        _ => return Err(InnerApiError::BadRequest("Invalid video source type".to_string()).into()),
    };
    if updated.rows_affected == 0 {
        return Err(InnerApiError::NotFound(id).into());
    }
    Ok(ApiResponse::ok(request.hidden))
}

/// 获取视频来源详情
pub async fn get_video_sources_details(
    Extension(db): Extension<DatabaseConnection>,
) -> Result<ApiResponse<VideoSourcesDetailsResponse>, ApiError> {
    let (mut collections, mut favorites, mut submissions, mut watch_later) = tokio::try_join!(
        collection::Entity::find()
            .select_only()
            .columns([
                collection::Column::Id,
                collection::Column::Name,
                collection::Column::Path,
                collection::Column::Rule,
                collection::Column::FilterOption,
                collection::Column::Enabled,
                collection::Column::SaveOptions,
                collection::Column::LatestRowAt
            ])
            .into_model::<VideoSourceDetail>()
            .all(&db),
        favorite::Entity::find()
            .select_only()
            .columns([
                favorite::Column::Id,
                favorite::Column::Name,
                favorite::Column::Path,
                favorite::Column::Rule,
                favorite::Column::FilterOption,
                favorite::Column::Enabled,
                favorite::Column::SaveOptions,
                favorite::Column::LatestRowAt
            ])
            .into_model::<VideoSourceDetail>()
            .all(&db),
        submission::Entity::find()
            .select_only()
            .column_as(submission::Column::UpperName, "name")
            .columns([
                submission::Column::Id,
                submission::Column::Path,
                submission::Column::Enabled,
                submission::Column::Rule,
                submission::Column::FilterOption,
                submission::Column::UseDynamicApi,
                submission::Column::SaveOptions,
                submission::Column::LatestRowAt
            ])
            .into_model::<VideoSourceDetail>()
            .all(&db),
        watch_later::Entity::find()
            .select_only()
            .column_as(Expr::value("稍后再看"), "name")
            .columns([
                watch_later::Column::Id,
                watch_later::Column::Path,
                watch_later::Column::Enabled,
                watch_later::Column::Rule,
                watch_later::Column::FilterOption,
                watch_later::Column::SaveOptions,
                watch_later::Column::LatestRowAt
            ])
            .into_model::<VideoSourceDetail>()
            .all(&db)
    )?;
    if watch_later.is_empty() {
        watch_later.push(VideoSourceDetail {
            id: 1,
            name: "稍后再看".to_string(),
            path: String::new(),
            rule: None,
            filter_option: None,
            rule_display: None,
            use_dynamic_api: None,
            enabled: false,
            save_options: Some(Default::default()),
            latest_row_at: None,
        })
    }
    for sources in [&mut collections, &mut favorites, &mut submissions, &mut watch_later] {
        sources.iter_mut().for_each(|item| {
            if let Some(rule) = &item.rule {
                item.rule_display = Some(rule.to_string());
            }
            item.latest_row_at = item.latest_row_at.filter(|dt| dt.and_utc().timestamp() != 0);
            item.save_options = Some(item.save_options.clone().unwrap_or_default());
        });
    }
    Ok(ApiResponse::ok(VideoSourcesDetailsResponse {
        collections,
        favorites,
        submissions,
        watch_later,
    }))
}

pub async fn get_video_sources_default_path(
    Path(source_type): Path<String>,
    Query(params): Query<DefaultPathRequest>,
) -> Result<ApiResponse<String>, ApiError> {
    let template_name = match source_type.as_str() {
        "favorites" => "favorite_default_path",
        "collections" => "collection_default_path",
        "submissions" => "submission_default_path",
        _ => return Err(InnerApiError::BadRequest("Invalid video source type".to_string()).into()),
    };
    let template = TEMPLATE.read();
    Ok(ApiResponse::ok(
        template.path_safe_render(template_name, &serde_json::to_value(params)?)?,
    ))
}

/// 更新视频来源
pub async fn update_video_source(
    Path((source_type, id)): Path<(String, i32)>,
    Extension(db): Extension<DatabaseConnection>,
    ValidatedJson(request): ValidatedJson<UpdateVideoSourceRequest>,
) -> Result<ApiResponse<UpdateVideoSourceResponse>, ApiError> {
    let rule_display = request.rule.as_ref().map(|rule| rule.to_string());
    let filter_option = request.filter_option.map(serde_json::to_value).transpose()?;
    let mut save_option_transition = None;
    let active_model = match source_type.as_str() {
        "collections" => collection::Entity::find_by_id(id).one(&db).await?.map(|model| {
            let previous_save_options = model.save_options.clone().unwrap_or_default();
            let next_save_options = request
                .save_options
                .clone()
                .unwrap_or_else(|| previous_save_options.clone());
            save_option_transition = Some((previous_save_options, next_save_options.clone()));
            let mut active_model: collection::ActiveModel = model.into();
            active_model.path = Set(request.path);
            active_model.enabled = Set(request.enabled);
            active_model.rule = Set(request.rule);
            active_model.filter_option = Set(filter_option);
            active_model.save_options = Set(Some(next_save_options));
            _ActiveModel::Collection(active_model)
        }),
        "favorites" => favorite::Entity::find_by_id(id).one(&db).await?.map(|model| {
            let previous_save_options = model.save_options.clone().unwrap_or_default();
            let next_save_options = request
                .save_options
                .clone()
                .unwrap_or_else(|| previous_save_options.clone());
            save_option_transition = Some((previous_save_options, next_save_options.clone()));
            let mut active_model: favorite::ActiveModel = model.into();
            active_model.path = Set(request.path);
            active_model.enabled = Set(request.enabled);
            active_model.rule = Set(request.rule);
            active_model.filter_option = Set(filter_option);
            active_model.save_options = Set(Some(next_save_options));
            _ActiveModel::Favorite(active_model)
        }),
        "submissions" => submission::Entity::find_by_id(id).one(&db).await?.map(|model| {
            let previous_save_options = model.save_options.clone().unwrap_or_default();
            let next_save_options = request
                .save_options
                .clone()
                .unwrap_or_else(|| previous_save_options.clone());
            save_option_transition = Some((previous_save_options, next_save_options.clone()));
            let mut active_model: submission::ActiveModel = model.into();
            active_model.path = Set(request.path);
            active_model.enabled = Set(request.enabled);
            active_model.rule = Set(request.rule);
            active_model.filter_option = Set(filter_option);
            active_model.save_options = Set(Some(next_save_options));
            if let Some(use_dynamic_api) = request.use_dynamic_api {
                active_model.use_dynamic_api = Set(use_dynamic_api);
            }
            _ActiveModel::Submission(active_model)
        }),
        "watch_later" => match watch_later::Entity::find_by_id(id).one(&db).await? {
            // 稍后再看需要做特殊处理，get 时如果稍后再看不存在返回的是 id 为 1 的假记录
            // 因此此处可能是更新也可能是插入，做个额外的处理
            Some(model) => {
                // 如果有记录，使用 id 对应的记录更新
                let previous_save_options = model.save_options.clone().unwrap_or_default();
                let next_save_options = request
                    .save_options
                    .clone()
                    .unwrap_or_else(|| previous_save_options.clone());
                save_option_transition = Some((previous_save_options, next_save_options.clone()));
                let mut active_model: watch_later::ActiveModel = model.into();
                active_model.path = Set(request.path);
                active_model.enabled = Set(request.enabled);
                active_model.rule = Set(request.rule);
                active_model.filter_option = Set(filter_option);
                active_model.save_options = Set(Some(next_save_options));
                Some(_ActiveModel::WatchLater(active_model))
            }
            None => {
                if id != 1 {
                    None
                } else {
                    // 如果没有记录且 id 为 1，插入一个新的稍后再看记录
                    let next_save_options = request.save_options.unwrap_or_default();
                    save_option_transition = Some((Default::default(), next_save_options.clone()));
                    Some(_ActiveModel::WatchLater(watch_later::ActiveModel {
                        path: Set(request.path),
                        enabled: Set(request.enabled),
                        rule: Set(request.rule),
                        filter_option: Set(filter_option),
                        save_options: Set(Some(next_save_options)),
                        ..Default::default()
                    }))
                }
            }
        },
        _ => return Err(InnerApiError::BadRequest("Invalid video source type".to_string()).into()),
    };
    let Some(active_model) = active_model else {
        return Err(InnerApiError::NotFound(id).into());
    };
    active_model.save(&db).await?;
    if let Some((previous, next)) = save_option_transition {
        reset_reenabled_save_subtasks(&source_type, id, &previous, &next, &db).await?;
    }
    Ok(ApiResponse::ok(UpdateVideoSourceResponse { rule_display }))
}

async fn reset_reenabled_save_subtasks(
    source_type: &str,
    id: i32,
    previous: &bili_sync_entity::save_options::SaveOptions,
    next: &bili_sync_entity::save_options::SaveOptions,
    db: &DatabaseConnection,
) -> Result<(), ApiError> {
    let mut video_offsets = Vec::new();
    if !previous.cover && next.cover {
        video_offsets.push(0);
    }
    if (!previous.title && next.title) || (!previous.description && next.description) {
        video_offsets.push(1);
    }
    if !previous.upper_avatar && next.upper_avatar {
        video_offsets.push(2);
    }
    if !previous.upper_info && next.upper_info {
        video_offsets.push(3);
    }
    if !previous.video_snapshot && next.video_snapshot {
        video_offsets.push(5);
    }
    let mut page_offsets = Vec::new();
    if !previous.cover && next.cover {
        page_offsets.push(0);
    }
    if !previous.video_file && next.video_file {
        page_offsets.push(1);
    }
    if (!previous.title && next.title) || (!previous.description && next.description) {
        page_offsets.push(2);
    }
    if !previous.danmaku && next.danmaku {
        page_offsets.push(3);
    }
    if !previous.subtitle && next.subtitle {
        page_offsets.push(4);
    }
    if video_offsets.is_empty() && page_offsets.is_empty() {
        return Ok(());
    }

    let video_source: Option<VideoSourceEnum> = match source_type {
        "collections" => collection::Entity::find_by_id(id).one(db).await?.map(Into::into),
        "favorites" => favorite::Entity::find_by_id(id).one(db).await?.map(Into::into),
        "submissions" => submission::Entity::find_by_id(id).one(db).await?.map(Into::into),
        "watch_later" => watch_later::Entity::find_by_id(id).one(db).await?.map(Into::into),
        _ => return Err(InnerApiError::BadRequest("Invalid video source type".to_string()).into()),
    };
    let Some(video_source) = video_source else {
        return Err(InnerApiError::NotFound(id).into());
    };
    let txn = db.begin().await?;
    if !video_offsets.is_empty() {
        video::Entity::update_many()
            .filter(video_source.filter_expr())
            .col_expr(
                video::Column::DownloadStatus,
                VideoStatus::query_builder().reset_subtasks(&video_offsets),
            )
            .exec(&txn)
            .await?;
    }
    if !page_offsets.is_empty() {
        let video_ids = video::Entity::find()
            .filter(video_source.filter_expr())
            .select_only()
            .column(video::Column::Id)
            .into_query();
        page::Entity::update_many()
            .filter(page::Column::VideoId.in_subquery(video_ids))
            .col_expr(
                page::Column::DownloadStatus,
                PageStatus::query_builder().reset_subtasks(&page_offsets),
            )
            .exec(&txn)
            .await?;
    }
    txn.commit().await?;
    Ok(())
}

pub async fn remove_video_source(
    Path((source_type, id)): Path<(String, i32)>,
    Extension(db): Extension<DatabaseConnection>,
) -> Result<ApiResponse<bool>, ApiError> {
    // 不允许删除稍后再看
    let video_source: Option<VideoSourceEnum> = match source_type.as_str() {
        "collections" => collection::Entity::find_by_id(id).one(&db).await?.map(Into::into),
        "favorites" => favorite::Entity::find_by_id(id).one(&db).await?.map(Into::into),
        "submissions" => submission::Entity::find_by_id(id).one(&db).await?.map(Into::into),
        _ => return Err(InnerApiError::BadRequest("Invalid video source type".to_string()).into()),
    };
    let Some(video_source) = video_source else {
        return Err(InnerApiError::NotFound(id).into());
    };
    let txn = db.begin().await?;
    page::Entity::delete_many()
        .filter(
            page::Column::VideoId.in_subquery(
                video::Entity::find()
                    .filter(video_source.filter_expr())
                    .select_only()
                    .column(video::Column::Id)
                    .as_query()
                    .to_owned(),
            ),
        )
        .exec(&txn)
        .await?;
    video::Entity::delete_many()
        .filter(video_source.filter_expr())
        .exec(&txn)
        .await?;
    video_source.delete_from_db(&txn).await?;
    txn.commit().await?;
    Ok(ApiResponse::ok(true))
}

pub async fn evaluate_video_source(
    Path((source_type, id)): Path<(String, i32)>,
    Extension(db): Extension<DatabaseConnection>,
) -> Result<ApiResponse<bool>, ApiError> {
    // 找出对应 source 的规则与 video 筛选条件
    let (rule, filter_condition) = match source_type.as_str() {
        "collections" => (
            collection::Entity::find_by_id(id)
                .select_only()
                .column(collection::Column::Rule)
                .into_tuple::<Option<Rule>>()
                .one(&db)
                .await?
                .and_then(|r| r),
            video::Column::CollectionId.eq(id),
        ),
        "favorites" => (
            favorite::Entity::find_by_id(id)
                .select_only()
                .column(favorite::Column::Rule)
                .into_tuple::<Option<Rule>>()
                .one(&db)
                .await?
                .and_then(|r| r),
            video::Column::FavoriteId.eq(id),
        ),
        "submissions" => (
            submission::Entity::find_by_id(id)
                .select_only()
                .column(submission::Column::Rule)
                .into_tuple::<Option<Rule>>()
                .one(&db)
                .await?
                .and_then(|r| r),
            video::Column::SubmissionId.eq(id),
        ),
        "watch_later" => (
            watch_later::Entity::find_by_id(id)
                .select_only()
                .column(watch_later::Column::Rule)
                .into_tuple::<Option<Rule>>()
                .one(&db)
                .await?
                .and_then(|r| r),
            video::Column::WatchLaterId.eq(id),
        ),
        _ => return Err(InnerApiError::BadRequest("Invalid video source type".to_string()).into()),
    };
    let videos: Vec<(video::Model, Vec<page::Model>)> = video::Entity::find()
        .filter(filter_condition)
        .find_with_related(page::Entity)
        .all(&db)
        .await?;
    let video_should_download_pairs = videos
        .into_iter()
        .map(|(video, pages)| (video.id, rule.evaluate_model(&video, &pages)))
        .collect::<Vec<(i32, bool)>>();
    let txn = db.begin().await?;
    for chunk in video_should_download_pairs.chunks(500) {
        let sql = format!(
            "WITH tempdata(id, should_download) AS (VALUES {}) \
            UPDATE video \
            SET should_download = tempdata.should_download \
            FROM tempdata \
            WHERE video.id = tempdata.id",
            chunk.iter().map(|item| format!("({}, {})", item.0, item.1)).join(", ")
        );
        txn.execute_unprepared(&sql).await?;
    }
    txn.commit().await?;
    Ok(ApiResponse::ok(true))
}

pub async fn full_sync_video_source(
    Path((source_type, id)): Path<(String, i32)>,
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili_client): Extension<Arc<BiliClient>>,
    Json(request): Json<FullSyncVideoSourceRequest>,
) -> Result<ApiResponse<FullSyncVideoSourceResponse>, ApiError> {
    // 投稿列表、差集和文件删除都在运行锁内，防止旧下载任务重新插回已移除的视频。
    let _guard = DownloadTaskManager::get().wait_and_acquire().await;
    let video_source: Option<VideoSourceEnum> = match source_type.as_str() {
        "collections" => collection::Entity::find_by_id(id).one(&db).await?.map(Into::into),
        "favorites" => favorite::Entity::find_by_id(id).one(&db).await?.map(Into::into),
        "submissions" => submission::Entity::find_by_id(id).one(&db).await?.map(Into::into),
        "watch_later" => watch_later::Entity::find_by_id(id).one(&db).await?.map(Into::into),
        _ => return Err(InnerApiError::BadRequest("Invalid video source type".to_string()).into()),
    };
    let Some(video_source) = video_source else {
        return Err(InnerApiError::NotFound(id).into());
    };
    let credential = &VersionedConfig::get().read().credential;
    let filter_expr = video_source.filter_expr();
    let (_, video_streams) = video_source.refresh(&bili_client, credential, &db).await?;
    let all_videos = video_streams
        .try_collect::<Vec<_>>()
        .await
        .context("failed to read all videos from video stream")?;
    let all_bvids = all_videos.into_iter().map(|v| v.bvid_owned()).collect::<HashSet<_>>();
    let videos_to_remove = video::Entity::find()
        .filter(video::Column::Bvid.is_not_in(all_bvids).and(filter_expr))
        .select_only()
        .columns([video::Column::Id, video::Column::Path])
        .into_tuple::<(i32, String)>()
        .all(&db)
        .await?;
    if videos_to_remove.is_empty() {
        return Ok(ApiResponse::ok(FullSyncVideoSourceResponse {
            removed_count: 0,
            warnings: None,
        }));
    }
    let remove_count = videos_to_remove.len();
    let (video_ids, video_paths): (Vec<i32>, Vec<String>) = videos_to_remove.into_iter().unzip();
    let txn = db.begin().await?;
    page::Entity::delete_many()
        .filter(page::Column::VideoId.is_in(video_ids.iter().copied()))
        .exec(&txn)
        .await?;
    video::Entity::delete_many()
        .filter(video::Column::Id.is_in(video_ids))
        .exec(&txn)
        .await?;
    txn.commit().await?;
    let warnings = if request.delete_local {
        let tasks = video_paths
            .into_iter()
            .filter_map(|path| {
                if path.is_empty() {
                    None
                } else {
                    Some(async move {
                        tokio::fs::remove_dir_all(&path)
                            .await
                            .with_context(|| format!("failed to remove {path}"))?;
                        Result::<_, anyhow::Error>::Ok(())
                    })
                }
            })
            .collect::<FuturesUnordered<_>>();
        Some(
            tasks
                .filter_map(|res| futures::future::ready(res.err().map(|e| format!("{:#}", e))))
                .collect::<Vec<_>>()
                .await,
        )
    } else {
        None
    };
    Ok(ApiResponse::ok(FullSyncVideoSourceResponse {
        removed_count: remove_count,
        warnings,
    }))
}

/// 新增收藏夹订阅
pub async fn insert_favorite(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili_client): Extension<Arc<BiliClient>>,
    ValidatedJson(request): ValidatedJson<InsertFavoriteRequest>,
) -> Result<ApiResponse<bool>, ApiError> {
    let credential = &VersionedConfig::get().read().credential;
    let favorite = FavoriteList::new(bili_client.as_ref(), request.fid.to_string(), credential);
    let favorite_info = favorite.get_info().await?;
    favorite::Entity::insert(favorite::ActiveModel {
        f_id: Set(favorite_info.id),
        name: Set(favorite_info.title.clone()),
        path: Set(request.path),
        enabled: Set(false),
        ..Default::default()
    })
    .exec(&db)
    .await?;
    Ok(ApiResponse::ok(true))
}

/// 新增合集/列表订阅
pub async fn insert_collection(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili_client): Extension<Arc<BiliClient>>,
    ValidatedJson(request): ValidatedJson<InsertCollectionRequest>,
) -> Result<ApiResponse<bool>, ApiError> {
    let credential = &VersionedConfig::get().read().credential;
    let collection = Collection::new(
        bili_client.as_ref(),
        CollectionItem {
            sid: request.sid.to_string(),
            mid: request.mid.to_string(),
            collection_type: request.collection_type,
        },
        credential,
    );
    let collection_info = collection.get_info().await?;
    collection::Entity::insert(collection::ActiveModel {
        s_id: Set(collection_info.sid),
        m_id: Set(collection_info.mid),
        r#type: Set(collection_info.collection_type.into()),
        name: Set(collection_info.name.clone()),
        path: Set(request.path),
        enabled: Set(false),
        ..Default::default()
    })
    .exec(&db)
    .await?;

    Ok(ApiResponse::ok(true))
}

/// 扫描 UP 主名下的全部合集与列表，标记其中已订阅的条目
pub async fn scan_upper_collections(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili_client): Extension<Arc<BiliClient>>,
    Json(request): Json<ScanUpperCollectionsRequest>,
) -> Result<ApiResponse<ScannedCollectionsResponse>, ApiError> {
    let credential = &VersionedConfig::get().read().credential;
    let found = Collection::list_by_upper(bili_client.as_ref(), credential, &request.upper_id.to_string()).await?;
    let sids = found.iter().map(|c| c.sid).collect::<Vec<_>>();
    let subscribed: HashSet<i64> = if sids.is_empty() {
        HashSet::new()
    } else {
        collection::Entity::find()
            .select_only()
            .column(collection::Column::SId)
            .filter(collection::Column::SId.is_in(sids))
            .filter(collection::Column::MId.eq(request.upper_id))
            .into_tuple()
            .all(&db)
            .await?
            .into_iter()
            .collect()
    };
    let collections = found
        .into_iter()
        .map(|c| ScannedCollection {
            sid: c.sid,
            collection_type: i32::from(c.collection_type),
            name: c.name,
            cover: c.cover,
            total: c.total,
            subscribed: subscribed.contains(&c.sid),
        })
        .collect();
    Ok(ApiResponse::ok(ScannedCollectionsResponse { collections }))
}

/// 批量订阅扫描出来的合集，已存在的条目直接跳过。
///
/// 注意：这里只登记合集本身，不会扫描本地已下载的文件。
/// 本地存在但库里没有记录的视频需要靠后续同步重新抓取录入，
/// 「扫描本地文件直接入库」属于已知未实现项，详见 Collection::list_by_upper 的说明。
pub async fn insert_collections(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili_client): Extension<Arc<BiliClient>>,
    ValidatedJson(request): ValidatedJson<InsertCollectionsRequest>,
) -> Result<ApiResponse<InsertCollectionsResponse>, ApiError> {
    if request.items.is_empty() {
        return Err(InnerApiError::BadRequest("请至少选择一个合集".to_string()).into());
    }
    let credential = &VersionedConfig::get().read().credential;
    let existing = collection::Entity::find()
        .select_only()
        .column(collection::Column::SId)
        .filter(collection::Column::MId.eq(request.mid))
        .into_tuple::<i64>()
        .all(&db)
        .await?
        .into_iter()
        .collect::<HashSet<_>>();
    let (mut inserted, mut skipped) = (0usize, 0usize);
    let mut seen = HashSet::new();
    // 先全部确认无误再落库，避免中途失败留下半批合集
    let mut to_insert = Vec::new();
    for item in request.items {
        if existing.contains(&item.sid) || !seen.insert(item.sid) {
            skipped += 1;
            continue;
        }
        let collection = Collection::new(
            bili_client.as_ref(),
            CollectionItem {
                sid: item.sid.to_string(),
                mid: request.mid.to_string(),
                collection_type: item.collection_type,
            },
            credential,
        );
        let info = collection.get_info().await?;
        ensure_matching_upper(&info, request.mid)?;
        to_insert.push(collection::ActiveModel {
            s_id: Set(info.sid),
            m_id: Set(info.mid),
            r#type: Set(info.collection_type.into()),
            name: Set(info.name.clone()),
            path: Set(request.path.clone()),
            enabled: Set(false),
            ..Default::default()
        });
    }
    if !to_insert.is_empty() {
        let txn = db.begin().await?;
        for model in to_insert {
            model.insert(&txn).await?;
            inserted += 1;
        }
        txn.commit().await?;
    }
    Ok(ApiResponse::ok(InsertCollectionsResponse { inserted, skipped }))
}

/// 合集详情必须与请求的 UP 主一致，避免把别的 UP 主的 sid 存进来
fn ensure_matching_upper(info: &CollectionInfo, mid: i64) -> Result<(), ApiError> {
    if info.mid != mid {
        return Err(InnerApiError::BadRequest("合集不属于该 UP 主，请重新扫描".to_string()).into());
    }
    Ok(())
}

/// 新增投稿订阅
pub async fn insert_submission(
    Extension(db): Extension<DatabaseConnection>,
    Extension(bili_client): Extension<Arc<BiliClient>>,
    ValidatedJson(request): ValidatedJson<InsertSubmissionRequest>,
) -> Result<ApiResponse<bool>, ApiError> {
    let credential = &VersionedConfig::get().read().credential;
    let submission = Submission::new(bili_client.as_ref(), request.upper_id.to_string(), credential);
    let upper = submission.get_info().await?;
    submission::Entity::insert(submission::ActiveModel {
        upper_id: Set(upper.mid.parse()?),
        upper_name: Set(upper.name),
        path: Set(request.path),
        enabled: Set(false),
        ..Default::default()
    })
    .exec(&db)
    .await?;
    Ok(ApiResponse::ok(true))
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse;
    use bili_sync_entity::save_options::SaveOptions;
    use bili_sync_migration::{Migrator, MigratorTrait};
    use sea_orm::Database;

    use super::*;

    fn rollback_steps(target: &str) -> u32 {
        Migrator::migrations()
            .iter()
            .rev()
            .position(|m| m.name() == target)
            .unwrap() as u32
            + 1
    }

    fn submission_fixture(id: i32, name: &str) -> submission::ActiveModel {
        submission::ActiveModel {
            id: Set(id),
            upper_id: Set(i64::from(id)),
            upper_name: Set(name.to_string()),
            path: Set(format!("/test/{name}")),
            created_at: Set(String::new()),
            latest_row_at: Set(chrono::Utc::now().naive_utc()),
            use_dynamic_api: Set(false),
            enabled: Set(true),
            rule: Set(None),
            filter_option: Set(None),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn submission_visibility_persists_and_old_rows_default_to_visible() -> Result<()> {
        let path = std::env::temp_dir().join(format!("bili-sync-submission-hidden-{}.sqlite", uuid::Uuid::new_v4()));
        let url = format!("sqlite:{}?mode=rwc", path.display());
        let db = Database::connect(&url).await?;
        Migrator::up(&db, None).await?;
        submission_fixture(1, "visible").insert(&db).await?;
        submission_fixture(2, "hidden").insert(&db).await?;

        // 迁移新增列时未写 hidden 的旧记录必须按 false 处理。
        assert!(!submission::Entity::find_by_id(1).one(&db).await?.unwrap().hidden);
        let response = get_video_sources(Extension(db.clone()))
            .await
            .unwrap_or_else(|_| panic!("video sources should load"))
            .into_response();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let json: serde_json::Value = serde_json::from_slice(&axum::body::to_bytes(response.into_body(), 8192).await?)?;
        assert_eq!(json["data"]["submission"].as_array().unwrap().len(), 2);
        assert_eq!(json["data"]["hidden_submission"].as_array().unwrap().len(), 0);

        update_video_source_hidden(
            Path(("submissions".to_string(), 2)),
            Extension(db.clone()),
            Json(UpdateVideoSourceHiddenRequest { hidden: true }),
        )
        .await
        .unwrap_or_else(|_| panic!("hiding a submission should succeed"));
        let invalid = update_video_source_hidden(
            Path(("submissions".to_string(), 999)),
            Extension(db.clone()),
            Json(UpdateVideoSourceHiddenRequest { hidden: true }),
        )
        .await
        .err()
        .expect("unknown submission ids must be rejected");
        assert_eq!(invalid.into_response().status(), axum::http::StatusCode::NOT_FOUND);
        db.close().await?;

        // 模拟服务重启后重新连接同一个 SQLite 文件。
        let db = Database::connect(&url).await?;
        assert!(submission::Entity::find_by_id(2).one(&db).await?.unwrap().hidden);
        let response = get_video_sources(Extension(db.clone()))
            .await
            .unwrap_or_else(|_| panic!("video sources should load after restart"))
            .into_response();
        let json: serde_json::Value = serde_json::from_slice(&axum::body::to_bytes(response.into_body(), 8192).await?)?;
        assert_eq!(json["data"]["submission"].as_array().unwrap().len(), 1);
        assert_eq!(json["data"]["hidden_submission"][0]["id"], 2);

        // 回滚新保存配置、模型服务、Operator 与隐藏标记迁移，投稿来源本体保留；重新升级后默认恢复可见。
        Migrator::down(&db, Some(rollback_steps("m20261205_000001_add_submission_hidden"))).await?;
        Migrator::up(&db, None).await?;
        assert_eq!(submission::Entity::find().count(&db).await?, 2);
        assert!(!submission::Entity::find_by_id(2).one(&db).await?.unwrap().hidden);
        db.close().await?;
        tokio::fs::remove_file(path).await?;
        Ok(())
    }

    async fn insert_source_fixtures(db: &DatabaseConnection) -> Result<()> {
        let now = chrono::Utc::now().naive_utc();

        favorite::ActiveModel {
            id: Set(1),
            f_id: Set(1),
            name: Set("favorite".into()),
            path: Set("/test/favorite".into()),
            created_at: Set(String::new()),
            latest_row_at: Set(now),
            rule: Set(None),
            filter_option: Set(None),
            enabled: Set(true),
            save_options: Set(None),
            ..Default::default()
        }
        .insert(db)
        .await?;
        collection::ActiveModel {
            id: Set(1),
            s_id: Set(1),
            m_id: Set(1),
            name: Set("collection".into()),
            r#type: Set(1),
            path: Set("/test/collection".into()),
            created_at: Set(String::new()),
            latest_row_at: Set(now),
            rule: Set(None),
            filter_option: Set(None),
            enabled: Set(true),
            save_options: Set(None),
            ..Default::default()
        }
        .insert(db)
        .await?;
        submission_fixture(1, "submission").insert(db).await?;
        watch_later::ActiveModel {
            id: Set(1),
            path: Set("/test/watch-later".into()),
            created_at: Set(String::new()),
            latest_row_at: Set(now),
            rule: Set(None),
            filter_option: Set(None),
            enabled: Set(true),
            save_options: Set(None),
            ..Default::default()
        }
        .insert(db)
        .await?;

        Ok(())
    }

    #[tokio::test]
    async fn visibility_routes_preserve_source_settings_and_keep_hidden_sources_manageable() -> Result<()> {
        use axum::body::{Body, to_bytes};
        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let db = Database::connect("sqlite::memory:").await?;
        Migrator::up(&db, None).await?;
        let app = router().layer(Extension(db.clone()));
        let put_hidden = |key: &str, hidden: bool| {
            Request::put(format!("/video-sources/{key}/1/hidden"))
                .header("Content-Type", "application/json")
                .body(Body::from(serde_json::json!({ "hidden": hidden }).to_string()))
                .unwrap()
        };
        let list = |path: &'static str| {
            let app = app.clone();
            async move {
                let response = app.oneshot(Request::get(path).body(Body::empty())?).await?;
                assert_eq!(response.status(), StatusCode::OK);
                let json: serde_json::Value = serde_json::from_slice(&to_bytes(response.into_body(), 16384).await?)?;
                Ok::<_, anyhow::Error>(json["data"].clone())
            }
        };

        // A settings placeholder must neither leak into the picker nor become a real source on hide.
        assert_eq!(list("/video-sources").await?["watch_later"], serde_json::json!([]));
        assert_eq!(list("/video-sources/details").await?["watch_later"][0]["id"], 1);
        assert_eq!(
            app.clone().oneshot(put_hidden("watch_later", true)).await?.status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(watch_later::Entity::find().count(&db).await?, 0);
        assert_eq!(
            app.clone().oneshot(put_hidden("unknown", true)).await?.status(),
            StatusCode::BAD_REQUEST
        );

        insert_source_fixtures(&db).await?;
        let before = list("/video-sources/details").await?;
        let types = [
            ("collections", "collection"),
            ("favorites", "favorite"),
            ("submissions", "submission"),
            ("watch_later", "watch_later"),
        ];
        for (path, key) in types {
            for _ in 0..2 {
                let response = app.clone().oneshot(put_hidden(path, true)).await?;
                assert_eq!(response.status(), StatusCode::OK);
                let sources = list("/video-sources").await?;
                assert_eq!(sources[key], serde_json::json!([]));
                assert_eq!(sources[format!("hidden_{key}")][0]["id"], 1);
            }
        }
        assert_eq!(list("/video-sources/details").await?, before);
        for (path, key) in types {
            assert_eq!(
                app.clone().oneshot(put_hidden(path, false)).await?.status(),
                StatusCode::OK
            );
            let sources = list("/video-sources").await?;
            assert_eq!(sources[key][0]["id"], 1);
            assert_eq!(sources[format!("hidden_{key}")], serde_json::json!([]));
        }

        // Upgrade from the old schema with existing rows and an already-hidden submission.
        for (path, _) in types {
            assert_eq!(
                app.clone().oneshot(put_hidden(path, true)).await?.status(),
                StatusCode::OK
            );
        }
        Migrator::down(&db, Some(rollback_steps("m20261214_000003_video_source_hidden"))).await?;
        Migrator::up(&db, None).await?;
        let sources = list("/video-sources").await?;
        assert_eq!(sources["hidden_submission"][0]["id"], 1);
        for key in ["collection", "favorite", "watch_later"] {
            assert_eq!(sources[key][0]["id"], 1);
        }
        assert_eq!(list("/video-sources/details").await?, before);
        Ok(())
    }

    #[tokio::test]
    async fn save_options_persist_for_all_sources_and_reenable_resets_only_affected_tasks() -> Result<()> {
        let path = std::env::temp_dir().join(format!("bili-sync-save-options-{}.sqlite", uuid::Uuid::new_v4()));
        let url = format!("sqlite:{}?mode=rwc", path.display());
        let db = Database::connect(&url).await?;
        Migrator::up(&db, None).await?;
        insert_source_fixtures(&db).await?;
        let now = chrono::Utc::now().naive_utc();

        let all_disabled = SaveOptions {
            video_file: false,
            cover: false,
            title: false,
            description: false,
            video_snapshot: false,
            upper_avatar: false,
            upper_info: false,
            danmaku: false,
            subtitle: false,
        };
        for (source_type, id) in [
            ("favorites", 1),
            ("collections", 1),
            ("submissions", 1),
            ("watch_later", 1),
        ] {
            update_video_source(
                Path((source_type.to_string(), id)),
                Extension(db.clone()),
                ValidatedJson(UpdateVideoSourceRequest {
                    path: format!("/test/{source_type}"),
                    enabled: true,
                    rule: None,
                    filter_option: None,
                    use_dynamic_api: Some(false),
                    save_options: Some(all_disabled.clone()),
                }),
            )
            .await
            .unwrap_or_else(|_| panic!("{source_type} save options should update"));
        }

        let expected = SaveOptions::default();
        let video_status = VideoStatus::from([7, 7, 7, 7, 7, 7]).into();
        let page_status = PageStatus::from([7, 7, 7, 7, 7]).into();
        for (video_id, collection_id, favorite_id, submission_id, watch_later_id) in [
            (1, None, Some(1), None, None),
            (2, Some(1), None, None, None),
            (3, None, None, Some(1), None),
            (4, None, None, None, Some(1)),
        ] {
            video::ActiveModel {
                id: Set(video_id),
                collection_id: Set(collection_id),
                favorite_id: Set(favorite_id),
                submission_id: Set(submission_id),
                watch_later_id: Set(watch_later_id),
                upper_id: Set(1),
                upper_name: Set("upper".into()),
                upper_face: Set(String::new()),
                name: Set("video".into()),
                path: Set(String::new()),
                category: Set(2),
                bvid: Set(format!("BV{video_id}")),
                intro: Set(String::new()),
                cover: Set(String::new()),
                ctime: Set(now),
                pubtime: Set(now),
                favtime: Set(now),
                download_status: Set(video_status),
                valid: Set(true),
                should_download: Set(true),
                single_page: Set(Some(true)),
                created_at: Set(String::new()),
                ..Default::default()
            }
            .insert(&db)
            .await?;
        }
        for video_id in 1..=4 {
            page::ActiveModel {
                id: Set(video_id),
                video_id: Set(video_id),
                cid: Set(i64::from(video_id)),
                pid: Set(1),
                name: Set("page".into()),
                duration: Set(1),
                download_status: Set(page_status),
                created_at: Set(String::new()),
                ..Default::default()
            }
            .insert(&db)
            .await?;
        }

        update_video_source(
            Path(("favorites".to_string(), 1)),
            Extension(db.clone()),
            ValidatedJson(UpdateVideoSourceRequest {
                path: "/test/favorites".into(),
                enabled: true,
                rule: None,
                filter_option: None,
                use_dynamic_api: None,
                save_options: Some(expected.clone()),
            }),
        )
        .await
        .unwrap_or_else(|_| panic!("favorite save options should re-enable"));
        assert_eq!(
            <[u32; 6]>::from(VideoStatus::from(
                video::Entity::find_by_id(1).one(&db).await?.unwrap().download_status
            )),
            [0, 0, 0, 0, 7, 0]
        );
        assert_eq!(
            <[u32; 5]>::from(PageStatus::from(
                page::Entity::find_by_id(1).one(&db).await?.unwrap().download_status
            )),
            [0, 0, 0, 0, 0]
        );
        // 其余三个源未发生开关变化，状态不能被连带重置。
        assert_eq!(
            video::Entity::find_by_id(2).one(&db).await?.unwrap().download_status,
            video_status
        );
        assert_eq!(
            page::Entity::find_by_id(2).one(&db).await?.unwrap().download_status,
            page_status
        );
        db.close().await?;

        let db = Database::connect(&url).await?;
        let response = get_video_sources_details(Extension(db.clone()))
            .await
            .unwrap_or_else(|_| panic!("video source details should reload"))
            .into_response();
        let json: serde_json::Value =
            serde_json::from_slice(&axum::body::to_bytes(response.into_body(), 16384).await?)?;
        for key in ["favorites", "collections", "submissions", "watch_later"] {
            let source = json["data"][key].as_array().unwrap().first().unwrap();
            assert_eq!(source["saveOptions"]["videoFile"], key == "favorites");
            assert_eq!(source["saveOptions"]["subtitle"], key == "favorites");
        }
        db.close().await?;
        tokio::fs::remove_file(path).await?;
        Ok(())
    }

    #[tokio::test]
    async fn save_options_migration_backfills_nulls_and_reenables_snapshot_without_rerunning_existing_tasks()
    -> Result<()> {
        let db = Database::connect("sqlite::memory:").await?;
        Migrator::up(&db, None).await?;
        let now = chrono::Utc::now().naive_utc();
        favorite::ActiveModel {
            f_id: Set(1),
            name: Set("legacy".into()),
            path: Set("/test/legacy".into()),
            created_at: Set(String::new()),
            latest_row_at: Set(now),
            rule: Set(None),
            filter_option: Set(None),
            enabled: Set(true),
            save_options: Set(None),
            ..Default::default()
        }
        .insert(&db)
        .await?;
        video::ActiveModel {
            favorite_id: Set(Some(1)),
            upper_id: Set(1),
            upper_name: Set("upper".into()),
            upper_face: Set(String::new()),
            name: Set("legacy".into()),
            path: Set(String::new()),
            category: Set(2),
            bvid: Set("BVlegacySaveOptions".into()),
            intro: Set(String::new()),
            cover: Set(String::new()),
            ctime: Set(now),
            pubtime: Set(now),
            favtime: Set(now),
            download_status: Set(0x8000_7fff),
            valid: Set(true),
            should_download: Set(true),
            single_page: Set(Some(true)),
            created_at: Set(String::new()),
            ..Default::default()
        }
        .insert(&db)
        .await?;

        Migrator::down(&db, Some(rollback_steps("m20261210_000001_video_source_save_options"))).await?;
        Migrator::up(&db, None).await?;
        let favorite = favorite::Entity::find_by_id(1).one(&db).await?.unwrap();
        assert_eq!(favorite.save_options, None);
        let video = video::Entity::find_by_id(1).one(&db).await?.unwrap();
        assert_eq!(
            <[u32; 6]>::from(VideoStatus::from(video.download_status)),
            [7, 7, 7, 7, 7, 0],
            "migration must preserve all existing work and only reopen the new snapshot task"
        );
        Ok(())
    }
}
