use std::collections::BTreeMap;

use anyhow::{Result, bail, ensure};
use bili_sync_entity::*;
use chrono::{DateTime, Utc};
use sea_orm::sea_query::Condition;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, QuerySelect, QueryTrait};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const DEFAULT_LIMIT: u64 = 50;
const MAX_LIMIT: u64 = 200;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AnalyticsTool {
    Sources,
    Videos,
    Dynamics,
    Comments,
    UpperStats,
    VideoStats,
    ElecStats,
    TaskBoard,
}

impl AnalyticsTool {
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "sources" => Ok(Self::Sources),
            "videos" => Ok(Self::Videos),
            "dynamics" => Ok(Self::Dynamics),
            "comments" => Ok(Self::Comments),
            "upper_stats" => Ok(Self::UpperStats),
            "video_stats" => Ok(Self::VideoStats),
            "elec_stats" => Ok(Self::ElecStats),
            "task_board" => Ok(Self::TaskBoard),
            _ => bail!("未知分析工具 {value}"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Sources => "sources",
            Self::Videos => "videos",
            Self::Dynamics => "dynamics",
            Self::Comments => "comments",
            Self::UpperStats => "upper_stats",
            Self::VideoStats => "video_stats",
            Self::ElecStats => "elec_stats",
            Self::TaskBoard => "task_board",
        }
    }
}

pub const TOOL_CATALOG: &[(&str, &str)] = &[
    ("sources", "订阅来源、启用状态与最近更新时间"),
    ("videos", "视频标题、UP、有效性、时间范围与关键词聚合"),
    ("dynamics", "动态正文、类型、互动统计与时间范围"),
    ("comments", "本地评论、楼层、时间范围与关键词"),
    ("upper_stats", "UP 快照、对比与异常变化"),
    ("video_stats", "逐视频采样、增长与异常"),
    ("elec_stats", "充电累计人数与榜单可用性"),
    ("task_board", "Operator 任务、运行、审批和历史结果"),
];

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnalyticsQuery {
    #[serde(default)]
    pub from: Option<DateTime<Utc>>,
    #[serde(default)]
    pub to: Option<DateTime<Utc>>,
    #[serde(default)]
    pub uppers: Vec<i64>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub compare: bool,
    #[serde(default)]
    pub anomalies_only: bool,
    pub limit: Option<u64>,
}

impl AnalyticsQuery {
    fn limit(&self) -> u64 {
        self.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCoverage {
    pub from: Option<String>,
    pub to: Option<String>,
    pub row_count: usize,
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolEnvelope {
    pub tool: String,
    pub generated_at: String,
    pub freshness_at: Option<String>,
    pub coverage: ToolCoverage,
    pub rows: Vec<Value>,
    pub aggregates: Value,
    pub warnings: Vec<String>,
}

pub async fn execute(db: &DatabaseConnection, tool: AnalyticsTool, query: &AnalyticsQuery) -> Result<ToolEnvelope> {
    use AnalyticsTool::*;
    ensure!(
        query.uppers.len() <= 50 && query.uppers.iter().all(|id| *id > 0),
        "uppers 应为正整数 UID 列表"
    );
    ensure!(
        query.keywords.len() <= 20
            && query
                .keywords
                .iter()
                .all(|s| !s.trim().is_empty() && s.chars().count() <= 100),
        "关键词无效"
    );
    ensure!(
        !matches!((query.from,query.to),(Some(a),Some(b)) if a>b),
        "起止时间颠倒"
    );
    ensure!(
        query.limit.is_none_or(|n| (1..=MAX_LIMIT).contains(&n)),
        "limit 超出范围"
    );
    ensure!(!query.compare || tool == UpperStats, "此工具不支持 compare");
    ensure!(
        !query.anomalies_only || matches!(tool, Videos | Comments | Dynamics),
        "此工具不支持 anomaliesOnly"
    );
    ensure!(
        query.keywords.is_empty() || matches!(tool, Videos | VideoStats | Comments | Dynamics),
        "此工具不支持关键词"
    );
    ensure!(
        !matches!(tool, Sources | TaskBoard) || (query.uppers.is_empty() && query.from.is_none() && query.to.is_none()),
        "此工具仅接受 limit，不能忽略范围"
    );
    match tool {
        AnalyticsTool::Sources => sources(db, query).await,
        AnalyticsTool::Videos => videos(db, query).await,
        AnalyticsTool::Dynamics => dynamics(db, query).await,
        AnalyticsTool::Comments => comments(db, query).await,
        AnalyticsTool::UpperStats => upper_stats(db, query).await,
        AnalyticsTool::VideoStats => video_stats(db, query).await,
        AnalyticsTool::ElecStats => elec_stats(db, query).await,
        AnalyticsTool::TaskBoard => task_board(db, query).await,
    }
}

async fn sources(db: &DatabaseConnection, query: &AnalyticsQuery) -> Result<ToolEnvelope> {
    let dynamics = dynamic_source::Entity::find()
        .order_by_desc(dynamic_source::Column::LatestDynAt)
        .limit(query.limit())
        .all(db)
        .await?;
    let submissions = submission::Entity::find()
        .order_by_desc(submission::Column::LatestRowAt)
        .limit(query.limit())
        .all(db)
        .await?;
    let favorites = favorite::Entity::find()
        .order_by_desc(favorite::Column::LatestRowAt)
        .limit(query.limit())
        .all(db)
        .await?;
    let collections = collection::Entity::find()
        .order_by_desc(collection::Column::LatestRowAt)
        .limit(query.limit())
        .all(db)
        .await?;
    let mut rows = Vec::new();
    for source in dynamics {
        rows.push(json!({
            "type": "dynamic",
            "id": source.id,
            "upperId": source.upper_id,
            "name": source.upper_name,
            "enabled": source.enabled,
            "syncReply": source.sync_reply,
            "updatedAt": source.latest_dyn_at.and_utc().to_rfc3339()
        }));
    }
    for source in submissions {
        rows.push(json!({
            "type": "submission",
            "id": source.id,
            "upperId": source.upper_id,
            "name": source.upper_name,
            "enabled": source.enabled,
            "updatedAt": source.latest_row_at.and_utc().to_rfc3339()
        }));
    }
    for source in favorites {
        rows.push(json!({
            "type": "favorite",
            "id": source.id,
            "folderId": source.f_id,
            "name": source.name,
            "enabled": source.enabled,
            "updatedAt": source.latest_row_at.and_utc().to_rfc3339()
        }));
    }
    for source in collections {
        rows.push(json!({
            "type": "collection",
            "id": source.id,
            "sid": source.s_id,
            "mid": source.m_id,
            "name": source.name,
            "enabled": source.enabled,
            "updatedAt": source.latest_row_at.and_utc().to_rfc3339()
        }));
    }
    rows.sort_by(|a, b| b["updatedAt"].as_str().cmp(&a["updatedAt"].as_str()));
    let enabled = rows.iter().filter(|row| row["enabled"] == true).count();
    Ok(envelope(
        AnalyticsTool::Sources,
        rows,
        json!({"enabled": enabled}),
        None,
        query.limit(),
    ))
}

async fn videos(db: &DatabaseConnection, query: &AnalyticsQuery) -> Result<ToolEnvelope> {
    let mut find = video::Entity::find();
    if !query.uppers.is_empty() {
        find = find.filter(video::Column::UpperId.is_in(query.uppers.clone()));
    }
    if let Some(from) = query.from {
        find = find.filter(video::Column::Pubtime.gte(from.naive_utc()));
    }
    if let Some(to) = query.to {
        find = find.filter(video::Column::Pubtime.lte(to.naive_utc()));
    }
    if !query.keywords.is_empty() {
        let mut condition = Condition::any();
        for keyword in &query.keywords {
            condition = condition
                .add(video::Column::Name.contains(keyword))
                .add(video::Column::Intro.contains(keyword));
        }
        find = find.filter(condition);
    }
    if query.anomalies_only {
        find = find.filter(
            Condition::any()
                .add(video::Column::Valid.eq(false))
                .add(video::Column::DeletedAt.is_not_null()),
        );
    }
    let videos = find
        .order_by_desc(video::Column::Pubtime)
        .limit(query.limit())
        .all(db)
        .await?;
    let rows = videos
        .iter()
        .map(|video| {
            json!({
                "id": video.id,
                "bvid": video.bvid,
                "title": video.name,
                "upperId": video.upper_id,
                "upperName": video.upper_name,
                "publishedAt": video.pubtime.and_utc().to_rfc3339(),
                "valid": video.valid,
                "deletedAt": video.deleted_at.map(|value| value.and_utc().to_rfc3339()),
                "views": null
            })
        })
        .collect::<Vec<_>>();
    let mut by_upper = BTreeMap::<String, usize>::new();
    for video in &videos {
        *by_upper.entry(video.upper_name.clone()).or_default() += 1;
    }
    let by_topic = topic_counts(
        videos
            .iter()
            .map(|video| format!("{} {}", video.name, video.intro))
            .collect::<Vec<_>>()
            .as_slice(),
        &query.keywords,
    );
    let freshness = videos.iter().map(|video| video.pubtime).max();
    Ok(envelope(
        AnalyticsTool::Videos,
        rows,
        json!({
            "byUpper": by_upper,
            "byTopic": by_topic,
            "invalid": videos.iter().filter(|video| !video.valid).count(),
            "deleted": videos.iter().filter(|video| video.deleted_at.is_some()).count()
        }),
        freshness,
        query.limit(),
    ))
}

async fn dynamics(db: &DatabaseConnection, query: &AnalyticsQuery) -> Result<ToolEnvelope> {
    let mut source_query = dynamic_source::Entity::find();
    if !query.uppers.is_empty() {
        source_query = source_query.filter(dynamic_source::Column::UpperId.is_in(query.uppers.clone()));
    }
    let sources = source_query.all(db).await?;
    let source_map = sources
        .into_iter()
        .map(|source| (source.id, source.upper_name))
        .collect::<BTreeMap<_, _>>();
    let mut find = dynamic::Entity::find();
    if !query.uppers.is_empty() {
        find = find.filter(dynamic::Column::SourceId.is_in(source_map.keys().copied()));
    }
    if query.anomalies_only {
        find = find.filter(dynamic::Column::Valid.eq(false));
    }
    if let Some(from) = query.from {
        find = find.filter(dynamic::Column::PubTs.gte(from.naive_utc()));
    }
    if let Some(to) = query.to {
        find = find.filter(dynamic::Column::PubTs.lte(to.naive_utc()));
    }
    if !query.keywords.is_empty() {
        let mut condition = Condition::any();
        for keyword in &query.keywords {
            condition = condition.add(dynamic::Column::Content.contains(keyword));
        }
        find = find.filter(condition);
    }
    let entries = find
        .order_by_desc(dynamic::Column::PubTs)
        .limit(query.limit())
        .all(db)
        .await?;
    let rows = entries
        .iter()
        .map(|entry| {
            json!({
                "id": entry.id,
                "source": source_map.get(&entry.source_id),
                "type": entry.dyn_type,
                "content": truncate(&entry.content, 800),
                "publishedAt": entry.pub_ts.and_utc().to_rfc3339(),
                "valid": entry.valid,
                "stat": entry.stat
            })
        })
        .collect::<Vec<_>>();
    let freshness = entries.iter().map(|entry| entry.pub_ts).max();
    let by_topic = topic_counts(
        entries
            .iter()
            .map(|entry| entry.content.clone())
            .collect::<Vec<_>>()
            .as_slice(),
        &query.keywords,
    );
    Ok(envelope(
        AnalyticsTool::Dynamics,
        rows,
        json!({"byTopic": by_topic}),
        freshness,
        query.limit(),
    ))
}

async fn comments(db: &DatabaseConnection, query: &AnalyticsQuery) -> Result<ToolEnvelope> {
    let mut find = reply::Entity::find();
    if !query.uppers.is_empty() {
        let source_ids = dynamic_source::Entity::find()
            .select_only()
            .column(dynamic_source::Column::Id)
            .filter(dynamic_source::Column::UpperId.is_in(query.uppers.clone()))
            .into_query();
        let dynamics = dynamic::Entity::find()
            .select_only()
            .column(dynamic::Column::Id)
            .filter(dynamic::Column::SourceId.in_subquery(source_ids))
            .into_query();
        find = find.filter(reply::Column::DynamicId.in_subquery(dynamics));
    }
    if let Some(from) = query.from {
        find = find.filter(reply::Column::Ctime.gte(from.naive_utc()));
    }
    if let Some(to) = query.to {
        find = find.filter(reply::Column::Ctime.lte(to.naive_utc()));
    }
    if !query.keywords.is_empty() {
        let mut condition = Condition::any();
        for keyword in &query.keywords {
            condition = condition.add(reply::Column::Content.contains(keyword));
        }
        find = find.filter(condition);
    }
    if query.anomalies_only {
        find = find.filter(reply::Column::Valid.eq(false));
    }
    let replies = find
        .order_by_desc(reply::Column::Ctime)
        .limit(query.limit())
        .all(db)
        .await?;
    let rows = replies
        .iter()
        .map(|reply| {
            json!({
                "rpid": reply.rpid,
                "dynamicId": reply.dynamic_id,
                "parentRpid": reply.parent_rpid,
                "author": reply.uname,
                "content": truncate(&reply.content, 800),
                "createdAt": reply.ctime.and_utc().to_rfc3339(),
                "valid": reply.valid
            })
        })
        .collect::<Vec<_>>();
    let freshness = replies.iter().map(|reply| reply.ctime).max();
    let by_topic = topic_counts(
        replies
            .iter()
            .map(|reply| reply.content.clone())
            .collect::<Vec<_>>()
            .as_slice(),
        &query.keywords,
    );
    Ok(envelope(
        AnalyticsTool::Comments,
        rows,
        json!({
            "byTopic": by_topic,
            "invalid": replies.iter().filter(|reply| !reply.valid).count()
        }),
        freshness,
        query.limit(),
    ))
}

async fn upper_stats(db: &DatabaseConnection, query: &AnalyticsQuery) -> Result<ToolEnvelope> {
    let mut find = upper_stat::Entity::find();
    if !query.uppers.is_empty() {
        find = find.filter(upper_stat::Column::UpperId.is_in(query.uppers.clone()));
    }
    if let Some(from) = query.from {
        find = find.filter(upper_stat::Column::RecordedAt.gte(from.naive_utc()));
    }
    if let Some(to) = query.to {
        find = find.filter(upper_stat::Column::RecordedAt.lte(to.naive_utc()));
    }
    let snapshots = find
        .order_by_desc(upper_stat::Column::RecordedAt)
        .limit(query.limit())
        .all(db)
        .await?;
    let rows = snapshots
        .iter()
        .map(|stat| {
            json!({
                "upperId": stat.upper_id,
                "name": stat.name,
                "fanCount": stat.fan_count,
                "followCount": stat.follow_count,
                "videoCount": stat.video_count,
                "viewCount": stat.view_count,
                "likeCount": stat.like_count,
                "recordedAt": stat.recorded_at.and_utc().to_rfc3339()
            })
        })
        .collect::<Vec<_>>();
    let freshness = snapshots.iter().map(|stat| stat.recorded_at).max();
    let comparison = if query.compare {
        compare_upper_snapshots(&snapshots)
    } else {
        Value::Array(Vec::new())
    };
    Ok(envelope(
        AnalyticsTool::UpperStats,
        rows,
        json!({"comparison": comparison}),
        freshness,
        query.limit(),
    ))
}

async fn video_stats(db: &DatabaseConnection, query: &AnalyticsQuery) -> Result<ToolEnvelope> {
    let mut find = video_stat::Entity::find();
    if !query.uppers.is_empty() {
        find = find.filter(video_stat::Column::UpperId.is_in(query.uppers.clone()));
    }
    if let Some(from) = query.from {
        find = find.filter(video_stat::Column::RecordedAt.gte(from.naive_utc()));
    }
    if let Some(to) = query.to {
        find = find.filter(video_stat::Column::RecordedAt.lte(to.naive_utc()));
    }
    if !query.keywords.is_empty() {
        let mut condition = Condition::any();
        for keyword in &query.keywords {
            condition = condition.add(video_stat::Column::Title.contains(keyword));
        }
        find = find.filter(condition);
    }
    let stats = find
        .order_by_desc(video_stat::Column::RecordedAt)
        .limit(query.limit())
        .all(db)
        .await?;
    let rows = stats
        .iter()
        .map(|stat| {
            json!({
                "bvid": stat.bvid,
                "title": stat.title,
                "upperId": stat.upper_id,
                "viewCount": stat.view_count,
                "likeCount": stat.like_count,
                "coinCount": stat.coin_count,
                "favoriteCount": stat.favorite_count,
                "shareCount": stat.share_count,
                "replyCount": stat.reply_count,
                "danmakuCount": stat.danmaku_count,
                "recordedAt": stat.recorded_at.and_utc().to_rfc3339()
            })
        })
        .collect::<Vec<_>>();
    let freshness = stats.iter().map(|stat| stat.recorded_at).max();
    Ok(envelope(
        AnalyticsTool::VideoStats,
        rows,
        json!({"sampledVideos": stats.iter().map(|stat| stat.bvid.as_str()).collect::<std::collections::BTreeSet<_>>().len()}),
        freshness,
        query.limit(),
    ))
}

async fn elec_stats(db: &DatabaseConnection, query: &AnalyticsQuery) -> Result<ToolEnvelope> {
    let mut find = elec_stat::Entity::find();
    if !query.uppers.is_empty() {
        find = find.filter(elec_stat::Column::UpperId.is_in(query.uppers.clone()));
    }
    if let Some(from) = query.from {
        find = find.filter(elec_stat::Column::RecordedAt.gte(from.naive_utc()));
    }
    if let Some(to) = query.to {
        find = find.filter(elec_stat::Column::RecordedAt.lte(to.naive_utc()));
    }
    let stats = find
        .order_by_desc(elec_stat::Column::RecordedAt)
        .limit(query.limit())
        .all(db)
        .await?;
    let rows = stats
        .iter()
        .map(|stat| {
            json!({
                "upperId": stat.upper_id,
                "show": stat.show,
                "state": stat.state,
                "total": stat.total,
                "listAvailable": stat.list_available,
                "recordedAt": stat.recorded_at.and_utc().to_rfc3339()
            })
        })
        .collect::<Vec<_>>();
    let freshness = stats.iter().map(|stat| stat.recorded_at).max();
    Ok(envelope(
        AnalyticsTool::ElecStats,
        rows,
        json!({"unavailable": stats.iter().filter(|stat| !stat.list_available).count()}),
        freshness,
        query.limit(),
    ))
}

async fn task_board(db: &DatabaseConnection, query: &AnalyticsQuery) -> Result<ToolEnvelope> {
    let tasks = operator_task::Entity::find()
        .order_by_desc(operator_task::Column::UpdatedAt)
        .limit(query.limit())
        .all(db)
        .await?;
    let runs = operator_run::Entity::find()
        .order_by_desc(operator_run::Column::Id)
        .limit(query.limit())
        .all(db)
        .await?;
    let approvals = operator_approval::Entity::find()
        .order_by_desc(operator_approval::Column::Id)
        .limit(query.limit())
        .all(db)
        .await?;
    let rows = tasks
        .iter()
        .map(|task| {
            let run = runs.iter().find(|run| run.task_id == task.id);
            let approval = approvals.iter().find(|approval| approval.task_id == task.id);
            json!({
                "taskId": task.id,
                "title": task.title,
                "mode": task.mode,
                "status": task.status,
                "run": run.map(|run| json!({
                    "id": run.id,
                    "status": run.status,
                    "phase": run.phase,
                    "current": run.current,
                    "total": run.total,
                    "riskState": run.risk_state
                })),
                "approval": approval.map(|approval| json!({
                    "id": approval.id,
                    "status": approval.status,
                    "summary": approval.summary
                })),
                "updatedAt": task.updated_at.and_utc().to_rfc3339()
            })
        })
        .collect::<Vec<_>>();
    let freshness = tasks.iter().map(|task| task.updated_at).max();
    Ok(envelope(
        AnalyticsTool::TaskBoard,
        rows,
        json!({
            "waitingForUser": tasks.iter().filter(|task| task.status == "waiting_for_user").count(),
            "running": runs.iter().filter(|run| run.status == "running").count(),
            "pendingApprovals": approvals.iter().filter(|approval| approval.status == "pending").count()
        }),
        freshness,
        query.limit(),
    ))
}

fn envelope(
    tool: AnalyticsTool,
    rows: Vec<Value>,
    aggregates: Value,
    freshness: Option<chrono::NaiveDateTime>,
    limit: u64,
) -> ToolEnvelope {
    let from = rows
        .iter()
        .filter_map(|row| {
            row["publishedAt"]
                .as_str()
                .or_else(|| row["createdAt"].as_str())
                .or_else(|| row["recordedAt"].as_str())
                .or_else(|| row["updatedAt"].as_str())
        })
        .min()
        .map(ToOwned::to_owned);
    let to = rows
        .iter()
        .filter_map(|row| {
            row["publishedAt"]
                .as_str()
                .or_else(|| row["createdAt"].as_str())
                .or_else(|| row["recordedAt"].as_str())
                .or_else(|| row["updatedAt"].as_str())
        })
        .max()
        .map(ToOwned::to_owned);
    ToolEnvelope {
        tool: tool.name().to_string(),
        generated_at: Utc::now().to_rfc3339(),
        freshness_at: freshness.map(|value| value.and_utc().to_rfc3339()),
        coverage: ToolCoverage {
            from,
            to,
            row_count: rows.len(),
            truncated: rows.len() as u64 >= limit,
        },
        rows,
        aggregates,
        warnings: Vec::new(),
    }
}

fn topic_counts(texts: &[String], keywords: &[String]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for keyword in keywords {
        let count = texts
            .iter()
            .filter(|text| text.to_lowercase().contains(&keyword.to_lowercase()))
            .count();
        counts.insert(keyword.clone(), count);
    }
    counts
}

fn compare_upper_snapshots(snapshots: &[upper_stat::Model]) -> Value {
    let mut latest = BTreeMap::<i64, &upper_stat::Model>::new();
    let mut previous = BTreeMap::<i64, &upper_stat::Model>::new();
    for snapshot in snapshots {
        if let std::collections::btree_map::Entry::Vacant(entry) = latest.entry(snapshot.upper_id) {
            entry.insert(snapshot);
        } else {
            previous.entry(snapshot.upper_id).or_insert(snapshot);
        }
    }
    Value::Array(
        latest
            .into_iter()
            .map(|(upper_id, current)| {
                let prior = previous.get(&upper_id).copied();
                json!({
                    "upperId": upper_id,
                    "name": current.name,
                    "fanDelta": current.fan_count - prior.map(|value| value.fan_count).unwrap_or(current.fan_count),
                    "viewDelta": current.view_count - prior.map(|value| value.view_count).unwrap_or(current.view_count),
                    "videoDelta": current.video_count - prior.map(|value| value.video_count).unwrap_or(current.video_count)
                })
            })
            .collect(),
    )
}

fn truncate(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let truncated = chars.by_ref().take(max_chars).collect::<String>();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn invalid_filters_fail_closed_and_uppers_scope_both_tools() -> Result<()> {
        use bili_sync_migration::{Migrator, MigratorTrait};
        use sea_orm::{ConnectionTrait, Database};
        assert!(serde_json::from_value::<AnalyticsQuery>(json!({"upper":[1]})).is_err());
        assert!(serde_json::from_value::<AnalyticsQuery>(json!({"uppers":"1"})).is_err());
        let db = Database::connect("sqlite::memory:").await?;
        Migrator::up(&db, None).await?;
        db.execute_unprepared(
            "INSERT INTO dynamic_source (id,upper_id,upper_name,path) VALUES (10,111,'A','a'),(20,222,'B','b')",
        )
        .await?;
        db.execute_unprepared(
            "INSERT INTO dynamic (id,source_id,dyn_type,content) VALUES ('d1',10,'','allow'),('d2',20,'','deny')",
        )
        .await?;
        db.execute_unprepared("INSERT INTO reply (rpid,dynamic_id,uname,avatar,content,ctime) VALUES (1,'d1','a','','allow',CURRENT_TIMESTAMP),(2,'d2','b','','deny',CURRENT_TIMESTAMP)").await?;
        let query = AnalyticsQuery {
            uppers: vec![111],
            ..Default::default()
        };
        for tool in [AnalyticsTool::Dynamics, AnalyticsTool::Comments] {
            let response = execute(&db, tool, &query).await?;
            assert_eq!(response.rows.len(), 1);
            assert_eq!(response.rows[0]["content"], "allow");
        }
        assert!(execute(&db, AnalyticsTool::Sources, &query).await.is_err());
        Ok(())
    }

    #[test]
    fn tool_whitelist_rejects_arbitrary_sql() {
        assert!(AnalyticsTool::parse("videos").is_ok());
        assert!(AnalyticsTool::parse("SELECT * FROM config").is_err());
    }

    #[test]
    fn limits_are_bounded() {
        let query = AnalyticsQuery {
            limit: Some(10_000),
            ..Default::default()
        };
        assert_eq!(query.limit(), MAX_LIMIT);
    }
}
