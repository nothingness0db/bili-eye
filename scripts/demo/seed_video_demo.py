#!/usr/bin/env python3
"""Seed an isolated bili-eye SQLite database with deterministic video demo data.

The script uses only the Python standard library and never contacts Bilibili or
another network service. Every row it owns is marked by the demo path prefix or
the demo BVID prefix, so --clean cannot remove ordinary application data.
"""

from __future__ import annotations

import argparse
import json
import sqlite3
import sys
from dataclasses import dataclass
from datetime import datetime, timedelta
from pathlib import Path
from typing import Any, Iterable


DEMO_PATH_PREFIX = "__bili_eye_demo__/"
DEMO_BVID_PREFIX = "BVDEMO"
DEMO_WATCH_LATER_ID = 990_040_001
DEMO_OPERATOR_CONVERSATION_ID = 990_070_001
DEMO_OPERATOR_TASK_ID = 990_071_001
DEMO_OPERATOR_RUN_ID = 990_072_001
DEMO_OPERATOR_APPROVAL_ID = 990_073_001
DEMO_OPERATOR_ARTIFACT_ID = 990_074_001
DEMO_NOW = datetime(2026, 12, 5, 9, 30, 0)

STATUS_OK = 7
STATUS_COMPLETED = (1 << 31) | 0x3FFFF

REQUIRED_SCHEMA = {
    "submission": {
        "id",
        "upper_id",
        "upper_name",
        "path",
        "created_at",
        "use_dynamic_api",
        "latest_row_at",
        "rule",
        "filter_option",
        "enabled",
        "hidden",
        "save_options",
    },
    "favorite": {
        "id",
        "f_id",
        "name",
        "path",
        "created_at",
        "latest_row_at",
        "rule",
        "filter_option",
        "enabled",
        "save_options",
    },
    "collection": {
        "id",
        "s_id",
        "m_id",
        "name",
        "type",
        "path",
        "created_at",
        "latest_row_at",
        "rule",
        "filter_option",
        "enabled",
        "save_options",
    },
    "watch_later": {
        "id",
        "path",
        "created_at",
        "latest_row_at",
        "rule",
        "filter_option",
        "enabled",
        "save_options",
    },
    "video": {
        "id",
        "collection_id",
        "favorite_id",
        "watch_later_id",
        "submission_id",
        "upper_id",
        "upper_name",
        "upper_face",
        "staff",
        "name",
        "path",
        "category",
        "bvid",
        "intro",
        "cover",
        "ctime",
        "pubtime",
        "favtime",
        "download_status",
        "valid",
        "deleted_at",
        "should_download",
        "tags",
        "single_page",
        "created_at",
    },
    "video_availability": {
        "bvid",
        "error_code",
        "checked_at",
        "retry_at",
    },
    "dynamic_source": {
        "id",
        "upper_id",
        "upper_name",
        "path",
        "created_at",
        "latest_dyn_at",
        "sync_reply",
        "enabled",
    },
    "dynamic": {
        "id",
        "video_bvid",
        "source_id",
        "dyn_type",
        "content",
        "pics",
        "stat",
        "pub_ts",
        "download_status",
        "path",
        "valid",
    },
    "reply": {
        "rpid",
        "dynamic_id",
        "parent_rpid",
        "uname",
        "avatar",
        "content",
        "images",
        "ctime",
        "download_status",
        "valid",
    },
    "upper_stat": {
        "id",
        "upper_id",
        "name",
        "sign",
        "face",
        "fan_count",
        "follow_count",
        "video_count",
        "dynamic_video_count",
        "total_video_count",
        "view_count",
        "like_count",
        "recorded_at",
    },
    "video_stat": {
        "id",
        "bvid",
        "aid",
        "upper_id",
        "title",
        "cover",
        "pubtime",
        "view_count",
        "like_count",
        "coin_count",
        "favorite_count",
        "share_count",
        "reply_count",
        "danmaku_count",
        "recorded_at",
    },
    "elec_stat": {
        "id",
        "upper_id",
        "show",
        "state",
        "total",
        "upower_count_show",
        "list_available",
        "recorded_at",
    },
    "operator_conversation": {
        "id",
        "title",
        "task_id",
        "status",
        "summary",
        "context_json",
        "model_source_id",
        "model_id",
        "model_name",
        "created_at",
        "updated_at",
        "last_message_at",
    },
    "operator_message": {
        "id",
        "conversation_id",
        "role",
        "content",
        "metadata_json",
        "token_count",
        "created_at",
    },
    "operator_task": {
        "id",
        "conversation_id",
        "title",
        "mode",
        "status",
        "goal",
        "context_json",
        "rules_json",
        "plan_json",
        "folder_id",
        "folder_name",
        "model_source_id",
        "model_id",
        "model_name",
        "created_at",
        "updated_at",
        "last_run_at",
    },
    "operator_run": {
        "id",
        "task_id",
        "status",
        "phase",
        "current",
        "total",
        "message",
        "risk_state",
        "cooldown_until",
        "started_at",
        "finished_at",
        "created_at",
    },
    "operator_approval": {
        "id",
        "task_id",
        "run_id",
        "kind",
        "status",
        "summary",
        "payload_json",
        "decided_at",
        "created_at",
    },
    "operator_candidate": {
        "id",
        "task_id",
        "run_id",
        "aid",
        "bvid",
        "title",
        "upper_id",
        "upper_name",
        "action",
        "selected",
        "score",
        "reason",
        "evidence_json",
        "source_url",
        "created_at",
    },
    "operator_rule": {
        "id",
        "task_id",
        "kind",
        "value",
        "source",
        "active",
        "created_at",
        "updated_at",
    },
    "operator_favorite_change": {
        "id",
        "task_id",
        "run_id",
        "folder_id",
        "bvid",
        "action",
        "status",
        "before_json",
        "after_json",
        "idempotency_key",
        "error",
        "created_at",
        "executed_at",
    },
    "operator_favorite_snapshot": {
        "id",
        "task_id",
        "folder_id",
        "bvid",
        "action",
        "payload_json",
        "created_at",
    },
    "operator_usage": {
        "id",
        "conversation_id",
        "task_id",
        "run_id",
        "provider",
        "model",
        "prompt_tokens",
        "completion_tokens",
        "total_tokens",
        "cost_micros",
        "created_at",
    },
    "operator_artifact": {
        "id",
        "task_id",
        "run_id",
        "kind",
        "title",
        "content_type",
        "content",
        "created_at",
    },
    "operator_model_source": {
        "id",
        "kind",
        "name",
        "base_url",
        "api_key_cipher",
        "secret_suffix",
        "status",
        "status_detail",
        "quota_summary",
        "last_checked_at",
        "enabled",
        "imported_from_eta",
        "device_session_json",
        "created_at",
        "updated_at",
    },
    "operator_model": {
        "id",
        "source_id",
        "model_id",
        "display_name",
        "context_window",
        "max_tokens",
        "enabled",
        "is_default",
        "discovered",
        "created_at",
    },
}


class SeedError(RuntimeError):
    """Raised when the target database is unsafe or incompatible."""


@dataclass(frozen=True)
class DemoSubmission:
    upper_id: int
    name: str
    slug: str
    enabled: bool
    use_dynamic_api: bool
    hidden: bool


@dataclass(frozen=True)
class DemoFavorite:
    f_id: int
    name: str
    slug: str
    enabled: bool


@dataclass(frozen=True)
class DemoCollection:
    s_id: int
    m_id: int
    name: str
    slug: str
    collection_type: int
    enabled: bool


@dataclass(frozen=True)
class DemoVideo:
    bvid: str
    title: str
    source_kind: str
    source_slug: str
    state: str
    age_hours: int
    category: int = 17


DEMO_SUBMISSIONS = (
    DemoSubmission(990_010_101, "Orbit Lab", "orbit-lab", True, False, False),
    DemoSubmission(990_010_102, "Pixel Forge", "pixel-forge", True, True, False),
    DemoSubmission(990_010_103, "Night Transit", "night-transit", True, False, False),
    DemoSubmission(990_010_104, "Field Notes", "field-notes", False, False, False),
    DemoSubmission(990_010_105, "Signal Garden", "signal-garden", True, False, False),
    DemoSubmission(990_010_106, "Paper Satellites", "paper-satellites", True, True, False),
    DemoSubmission(990_010_107, "Quiet Arcade", "quiet-arcade", True, False, True),
)

DEMO_FAVORITES = (
    DemoFavorite(990_020_101, "Watch With Coffee", "watch-with-coffee", True),
    DemoFavorite(990_020_102, "Reference Shelf", "reference-shelf", True),
    DemoFavorite(990_020_103, "Operator Reference", "operator-reference", False),
)

DEMO_COLLECTIONS = (
    DemoCollection(990_030_101, 990_010_101, "Build Notes", "build-notes", 1, True),
    DemoCollection(990_030_102, 990_010_102, "Winter Sessions", "winter-sessions", 2, True),
)

DEMO_VIDEOS = (
    DemoVideo("BVDEMO000001", "Building a tiny observatory desk", "submission", "orbit-lab", "completed", 1),
    DemoVideo("BVDEMO000002", "A failed timelapse rescue", "submission", "orbit-lab", "failed", 3),
    DemoVideo("BVDEMO000003", "Queued: editing the night sky", "submission", "pixel-forge", "waiting", 5),
    DemoVideo("BVDEMO000004", "Color grading a rainy street", "submission", "pixel-forge", "completed", 8),
    DemoVideo("BVDEMO000005", "Low-light camera test", "submission", "night-transit", "skipped", 11),
    DemoVideo("BVDEMO000006", "Members-only conductor notes", "submission", "night-transit", "invalid", 14),
    DemoVideo("BVDEMO000007", "Removed field recording", "submission", "field-notes", "deleted", 17),
    DemoVideo("BVDEMO000008", "Garden sensors, one year later", "submission", "signal-garden", "completed", 20),
    DemoVideo("BVDEMO000009", "Trying a smaller microphone rig", "submission", "paper-satellites", "failed", 23),
    DemoVideo("BVDEMO000010", "Arcade cabinet teardown", "submission", "quiet-arcade", "completed", 27),
    DemoVideo("BVDEMO000011", "Quiet Arcade season preview", "submission", "quiet-arcade", "waiting", 30),
    DemoVideo("BVDEMO000012", "冬季参考：雨夜市场慢行", "favorite", "watch-with-coffee", "waiting", 34),
    DemoVideo("BVDEMO000013", "冬季参考：旧周末推荐（已删除）", "favorite", "watch-with-coffee", "deleted", 38),
    DemoVideo("BVDEMO000014", "Color reference: winter coast", "favorite", "reference-shelf", "completed", 42),
    DemoVideo("BVDEMO000015", "Reference download with one error", "favorite", "reference-shelf", "failed", 46),
    DemoVideo("BVDEMO000016", "Build note 01: the workbench", "collection", "build-notes", "skipped", 50),
    DemoVideo("BVDEMO000017", "Build note 02: unavailable episode", "collection", "build-notes", "invalid", 55),
    DemoVideo("BVDEMO000018", "Winter session: city lights", "collection", "winter-sessions", "completed", 60),
    DemoVideo("BVDEMO000019", "Winter session: broken export", "collection", "winter-sessions", "failed", 65),
    DemoVideo("BVDEMO000020", "Winter session: removed bonus", "collection", "winter-sessions", "deleted", 70),
    DemoVideo("BVDEMO000021", "Saved for later: camera setup", "watch_later", "watch-later", "waiting", 75),
    DemoVideo("BVDEMO000022", "Saved for later: private upload", "watch_later", "watch-later", "invalid", 81),
    DemoVideo("BVDEMO000023", "Saved for later: filtered tutorial", "watch_later", "watch-later", "skipped", 87),
    DemoVideo("BVDEMO000024", "Saved for later: finishing touches", "watch_later", "watch-later", "completed", 93),
)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Seed an isolated bili-eye SQLite database with synthetic video demo data.",
    )
    parser.add_argument("--db", required=True, type=Path, help="Path to an isolated, already migrated data.sqlite")
    parser.add_argument(
        "--clean",
        action="store_true",
        help="Remove only rows carrying the bili-eye demo markers, then exit without reseeding",
    )
    return parser.parse_args()


def pack_status(values: Iterable[int]) -> int:
    packed = 0
    for offset, value in enumerate(values):
        if value < 0 or value > STATUS_OK:
            raise ValueError(f"invalid subtask status: {value}")
        packed |= value << (3 * offset)
    return packed


def demo_created_at(age_hours: int) -> str:
    return (DEMO_NOW - timedelta(hours=age_hours)).strftime("%Y-%m-%d %H:%M:%S")


def validate_schema(connection: sqlite3.Connection) -> None:
    missing: list[str] = []
    for table, required_columns in REQUIRED_SCHEMA.items():
        rows = connection.execute(f'PRAGMA table_info("{table}")').fetchall()
        if not rows:
            missing.append(f"table {table}")
            continue
        actual_columns = {row["name"] for row in rows}
        absent_columns = sorted(required_columns - actual_columns)
        if absent_columns:
            missing.append(f"{table}: {', '.join(absent_columns)}")
    if missing:
        raise SeedError(
            "target database does not match the current video-page schema; run the app migrations first:\n  "
            + "\n  ".join(missing)
        )


def ensure_demo_path(path: str, table: str, identity: str) -> None:
    normalized = path.replace("\\", "/")
    if not (normalized.startswith(DEMO_PATH_PREFIX) or f"/{DEMO_PATH_PREFIX}" in normalized):
        raise SeedError(f"refusing to overwrite non-demo {table} row {identity} at {path!r}")


def fetch_one(connection: sqlite3.Connection, sql: str, params: Iterable[Any]) -> sqlite3.Row | None:
    rows = connection.execute(sql, tuple(params)).fetchall()
    if len(rows) > 1:
        raise SeedError(f"expected at most one row, found {len(rows)}")
    return rows[0] if rows else None


def seed_submissions(connection: sqlite3.Connection) -> dict[str, int]:
    ids: dict[str, int] = {}
    for index, source in enumerate(DEMO_SUBMISSIONS):
        path = f"{DEMO_PATH_PREFIX}sources/submissions/{source.slug}"
        created_at = demo_created_at(150 + index)
        latest_row_at = demo_created_at(2 + index)
        existing = fetch_one(connection, "SELECT id, path FROM submission WHERE upper_id = ?", (source.upper_id,))
        values = (
            source.upper_id,
            source.name,
            path,
            created_at,
            int(source.use_dynamic_api),
            latest_row_at,
            None,
            None,
            int(source.enabled),
            int(source.hidden),
        )
        if existing is None:
            cursor = connection.execute(
                """
                INSERT INTO submission (
                    upper_id, upper_name, path, created_at, use_dynamic_api,
                    latest_row_at, rule, filter_option, enabled, hidden
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                values,
            )
            source_id = int(cursor.lastrowid)
        else:
            ensure_demo_path(existing["path"], "submission", str(source.upper_id))
            source_id = int(existing["id"])
            connection.execute(
                """
                UPDATE submission
                SET upper_name = ?, path = ?, created_at = ?, use_dynamic_api = ?,
                    latest_row_at = ?, rule = ?, filter_option = ?, enabled = ?, hidden = ?
                WHERE id = ?
                """,
                (
                    source.name,
                    path,
                    created_at,
                    int(source.use_dynamic_api),
                    latest_row_at,
                    None,
                    None,
                    int(source.enabled),
                    int(source.hidden),
                    source_id,
                ),
            )
        ids[source.slug] = source_id
    return ids


def seed_favorites(connection: sqlite3.Connection) -> dict[str, int]:
    ids: dict[str, int] = {}
    for index, source in enumerate(DEMO_FAVORITES):
        path = f"{DEMO_PATH_PREFIX}sources/favorites/{source.slug}"
        created_at = demo_created_at(170 + index)
        latest_row_at = demo_created_at(8 + index)
        existing = fetch_one(connection, "SELECT id, path FROM favorite WHERE f_id = ?", (source.f_id,))
        if existing is None:
            cursor = connection.execute(
                """
                INSERT INTO favorite (
                    f_id, name, path, created_at, latest_row_at, rule, filter_option, enabled
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    source.f_id,
                    source.name,
                    path,
                    created_at,
                    latest_row_at,
                    None,
                    None,
                    int(source.enabled),
                ),
            )
            source_id = int(cursor.lastrowid)
        else:
            ensure_demo_path(existing["path"], "favorite", str(source.f_id))
            source_id = int(existing["id"])
            connection.execute(
                """
                UPDATE favorite
                SET name = ?, path = ?, created_at = ?, latest_row_at = ?,
                    rule = ?, filter_option = ?, enabled = ?
                WHERE id = ?
                """,
                (
                    source.name,
                    path,
                    created_at,
                    latest_row_at,
                    None,
                    None,
                    int(source.enabled),
                    source_id,
                ),
            )
        ids[source.slug] = source_id
    return ids


def seed_collections(connection: sqlite3.Connection) -> dict[str, int]:
    ids: dict[str, int] = {}
    for index, source in enumerate(DEMO_COLLECTIONS):
        path = f"{DEMO_PATH_PREFIX}sources/collections/{source.slug}"
        created_at = demo_created_at(190 + index)
        latest_row_at = demo_created_at(15 + index)
        existing = fetch_one(
            connection,
            "SELECT id, path FROM collection WHERE s_id = ? AND m_id = ? AND type = ?",
            (source.s_id, source.m_id, source.collection_type),
        )
        if existing is None:
            cursor = connection.execute(
                """
                INSERT INTO collection (
                    s_id, m_id, name, type, path, created_at,
                    latest_row_at, rule, filter_option, enabled
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    source.s_id,
                    source.m_id,
                    source.name,
                    source.collection_type,
                    path,
                    created_at,
                    latest_row_at,
                    None,
                    None,
                    int(source.enabled),
                ),
            )
            source_id = int(cursor.lastrowid)
        else:
            ensure_demo_path(existing["path"], "collection", str(source.s_id))
            source_id = int(existing["id"])
            connection.execute(
                """
                UPDATE collection
                SET name = ?, path = ?, created_at = ?, latest_row_at = ?,
                    rule = ?, filter_option = ?, enabled = ?
                WHERE id = ?
                """,
                (
                    source.name,
                    path,
                    created_at,
                    latest_row_at,
                    None,
                    None,
                    int(source.enabled),
                    source_id,
                ),
            )
        ids[source.slug] = source_id
    return ids


def seed_watch_later(connection: sqlite3.Connection) -> dict[str, int]:
    path = f"{DEMO_PATH_PREFIX}sources/watch-later"
    existing = fetch_one(connection, "SELECT id, path FROM watch_later WHERE id = ?", (DEMO_WATCH_LATER_ID,))
    if existing is None:
        same_path = fetch_one(connection, "SELECT id, path FROM watch_later WHERE path = ?", (path,))
        if same_path is not None:
            return {"watch-later": int(same_path["id"])}
        connection.execute(
            """
            INSERT INTO watch_later (
                id, path, created_at, latest_row_at, rule, filter_option, enabled
            ) VALUES (?, ?, ?, ?, ?, ?, ?)
            """,
            (DEMO_WATCH_LATER_ID, path, demo_created_at(210), demo_created_at(20), None, None, 1),
        )
        return {"watch-later": DEMO_WATCH_LATER_ID}

    ensure_demo_path(existing["path"], "watch_later", str(DEMO_WATCH_LATER_ID))
    connection.execute(
        """
        UPDATE watch_later
        SET path = ?, created_at = ?, latest_row_at = ?, rule = ?, filter_option = ?, enabled = ?
        WHERE id = ?
        """,
        (path, demo_created_at(210), demo_created_at(20), None, None, 1, DEMO_WATCH_LATER_ID),
    )
    return {"watch-later": int(existing["id"])}


def video_state_values(state: str) -> tuple[int, int, str | None, int]:
    if state == "completed":
        return STATUS_COMPLETED, 1, None, 1
    if state == "waiting":
        return pack_status((0, 0, 0, 0, 0, 0)), 1, None, 1
    if state == "failed":
        return pack_status((4, STATUS_OK, 0, 0, 0, 0)), 1, None, 1
    if state == "skipped":
        return pack_status((0, 0, 0, 0, 0, 0)), 1, None, 0
    if state == "invalid":
        return pack_status((0, 0, 0, 0, 0, 0)), 0, None, 1
    if state == "deleted":
        return pack_status((0, 0, 0, 0, 0, 0)), 0, demo_created_at(24), 1
    raise ValueError(f"unknown demo video state: {state}")


def source_identity(
    video: DemoVideo,
    submission_ids: dict[str, int],
    favorite_ids: dict[str, int],
    collection_ids: dict[str, int],
    watch_later_id: int,
) -> tuple[Any, ...]:
    ids = {
        "collection_id": None,
        "favorite_id": None,
        "watch_later_id": None,
        "submission_id": None,
    }
    if video.source_kind == "submission":
        ids["submission_id"] = submission_ids[video.source_slug]
    elif video.source_kind == "favorite":
        ids["favorite_id"] = favorite_ids[video.source_slug]
    elif video.source_kind == "collection":
        ids["collection_id"] = collection_ids[video.source_slug]
    elif video.source_kind == "watch_later":
        ids["watch_later_id"] = watch_later_id
    else:
        raise ValueError(f"unknown source kind: {video.source_kind}")
    return (
        ids["collection_id"],
        ids["favorite_id"],
        ids["watch_later_id"],
        ids["submission_id"],
    )


def seed_videos(
    connection: sqlite3.Connection,
    submission_ids: dict[str, int],
    favorite_ids: dict[str, int],
    collection_ids: dict[str, int],
    watch_later_id: int,
    submissions_by_slug: dict[str, DemoSubmission],
) -> dict[str, int]:
    ids: dict[str, int] = {}
    for video in DEMO_VIDEOS:
        collection_id, favorite_id, watch_later_id_value, submission_id = source_identity(
            video,
            submission_ids,
            favorite_ids,
            collection_ids,
            watch_later_id,
        )
        existing = fetch_one(
            connection,
            """
            SELECT id, path FROM video
            WHERE bvid = ?
              AND ifnull(collection_id, -1) = ifnull(?, -1)
              AND ifnull(favorite_id, -1) = ifnull(?, -1)
              AND ifnull(watch_later_id, -1) = ifnull(?, -1)
              AND ifnull(submission_id, -1) = ifnull(?, -1)
            """,
            (video.bvid, collection_id, favorite_id, watch_later_id_value, submission_id),
        )

        if video.source_kind == "submission":
            source = submissions_by_slug[video.source_slug]
            upper_id = source.upper_id
            upper_name = source.name
        elif video.source_kind == "favorite":
            source = next(item for item in DEMO_FAVORITES if item.slug == video.source_slug)
            upper_id = 990_050_000 + DEMO_VIDEOS.index(video)
            upper_name = f"{source.name} creator"
        elif video.source_kind == "collection":
            source = next(item for item in DEMO_COLLECTIONS if item.slug == video.source_slug)
            upper_id = source.m_id
            upper_name = f"{source.name} creator"
        else:
            upper_id = 990_060_000 + DEMO_VIDEOS.index(video)
            upper_name = "Watch Later creator"

        path = f"{DEMO_PATH_PREFIX}videos/{video.source_kind}/{video.source_slug}/{video.bvid}"
        created_at = demo_created_at(video.age_hours)
        download_status, valid, deleted_at, should_download = video_state_values(video.state)
        tags = json.dumps(["bili-eye-demo", video.state], ensure_ascii=True, separators=(",", ":"))
        cover = f"/demo-covers/cover-{(DEMO_VIDEOS.index(video) % 8) + 1:02d}.svg"
        values = (
            collection_id,
            favorite_id,
            watch_later_id_value,
            submission_id,
            upper_id,
            upper_name,
            "",
            None,
            video.title,
            path,
            video.category,
            video.bvid,
            f"Synthetic {video.state} sample for the bili-eye video page.",
            cover,
            created_at,
            created_at,
            created_at,
            download_status,
            valid,
            deleted_at,
            should_download,
            tags,
            1,
            created_at,
        )
        if existing is None:
            cursor = connection.execute(
                """
                INSERT INTO video (
                    collection_id, favorite_id, watch_later_id, submission_id,
                    upper_id, upper_name, upper_face, staff, name, path, category,
                    bvid, intro, cover, ctime, pubtime, favtime, download_status,
                    valid, deleted_at, should_download, tags, single_page, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                values,
            )
            video_id = int(cursor.lastrowid)
        else:
            ensure_demo_path(existing["path"], "video", video.bvid)
            video_id = int(existing["id"])
            connection.execute(
                """
                UPDATE video
                SET collection_id = ?, favorite_id = ?, watch_later_id = ?, submission_id = ?,
                    upper_id = ?, upper_name = ?, upper_face = ?, staff = ?, name = ?,
                    path = ?, category = ?, bvid = ?, intro = ?, cover = ?, ctime = ?,
                    pubtime = ?, favtime = ?, download_status = ?, valid = ?,
                    deleted_at = ?, should_download = ?, tags = ?, single_page = ?,
                    created_at = ?
                WHERE id = ?
                """,
                values + (video_id,),
            )
        ids[video.bvid] = video_id

        if video.state == "invalid":
            connection.execute(
                """
                INSERT INTO video_availability (bvid, error_code, checked_at, retry_at)
                VALUES (?, 62002, ?, ?)
                ON CONFLICT(bvid) DO UPDATE SET
                    error_code = excluded.error_code,
                    checked_at = excluded.checked_at,
                    retry_at = excluded.retry_at
                """,
                (
                    video.bvid,
                    demo_created_at(5),
                    (DEMO_NOW + timedelta(hours=19)).strftime("%Y-%m-%d %H:%M:%S"),
                ),
            )
        elif video.state == "deleted":
            connection.execute(
                """
                INSERT INTO video_availability (bvid, error_code, checked_at, retry_at)
                VALUES (?, -404, ?, NULL)
                ON CONFLICT(bvid) DO UPDATE SET
                    error_code = excluded.error_code,
                    checked_at = excluded.checked_at,
                    retry_at = NULL
                """,
                (video.bvid, demo_created_at(5)),
            )
        else:
            connection.execute("DELETE FROM video_availability WHERE bvid = ?", (video.bvid,))
    return ids


def seed_operator_data(connection: sqlite3.Connection) -> None:
    """Seed typed analytics and one fully recoverable Operator preview."""
    now = DEMO_NOW.strftime("%Y-%m-%d %H:%M:%S")
    older = demo_created_at(12)
    demo_context = json.dumps(
        {
            "demo": True,
            "pathname": "/videos",
            "query": {"folder": "990020101"},
            "selectedFolderId": 990_020_101,
            "selectedFolderName": "Watch With Coffee",
        },
        ensure_ascii=False,
    )
    plan = {
        "mode": "favorite_maintenance",
        "title": "整理冬季参考素材",
        "goal": "清理收藏夹中已经失效的冬季参考视频",
        "favoriteAction": "remove",
        "searchTerms": ["冬季", "参考"],
        "keywords": ["冬季", "参考"],
        "exclusions": ["mid:990010107"],
        "folderId": 990_020_101,
        "folderName": "Watch With Coffee",
        "questions": [],
        "toolRequests": [],
    }
    demo_videos = {
        row["bvid"]: row
        for row in connection.execute(
            "SELECT * FROM video WHERE bvid IN (?, ?) ORDER BY bvid",
            ("BVDEMO000012", "BVDEMO000013"),
        ).fetchall()
    }
    if len(demo_videos) != 2:
        raise SeedError("Operator demo requires BVDEMO000012 and BVDEMO000013")

    connection.execute("DELETE FROM operator_model WHERE source_id BETWEEN 990100001 AND 990100004")
    connection.execute(
        "DELETE FROM operator_model_source WHERE id BETWEEN 990100001 AND 990100004"
    )
    connection.executemany(
        """
        INSERT INTO operator_model_source (
            id, kind, name, base_url, api_key_cipher, secret_suffix, status,
            status_detail, quota_summary, last_checked_at, enabled,
            imported_from_eta, device_session_json, created_at, updated_at
        ) VALUES (?, ?, ?, ?, NULL, ?, ?, ?, ?, ?, ?, 0, NULL, ?, ?)
        """,
        (
            (
                990_100_001,
                "deepseek",
                "DeepSeek",
                "https://api.deepseek.com/v1",
                "1234",
                "ready",
                "连接正常",
                "余额 $4.12",
                demo_created_at(1),
                1,
                older,
                now,
            ),
            (
                990_100_002,
                "opencode_zen",
                "OpenCode Zen",
                "https://opencode.ai/zen/v1",
                "5678",
                "ready",
                "连接正常",
                "订阅额度正常",
                demo_created_at(2),
                1,
                older,
                now,
            ),
            (
                990_100_003,
                "eta_gateway",
                "Eta Token Plan",
                "eta://gateway",
                None,
                "ready",
                "外部 Eta gateway 正常；Codex 已连接，Grok 登录需要处理",
                "Codex 剩余 78% · Grok 登录失效",
                demo_created_at(3),
                1,
                older,
                now,
            ),
            (
                990_100_004,
                "openrouter",
                "OpenRouter",
                "https://openrouter.ai/api/v1",
                "4321",
                "auth_expired",
                "API key 登录失效；请更新密钥",
                "按量计费",
                demo_created_at(4),
                0,
                older,
                now,
            ),
        ),
    )
    connection.executemany(
        """
        INSERT INTO operator_model (
            id, source_id, model_id, display_name, context_window, max_tokens,
            enabled, is_default, discovered, created_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, ?)
        """,
        (
            (990_101_001, 990_100_001, "deepseek-chat", "DeepSeek Chat", 131072, 16384, 1, 1, now),
            (990_101_002, 990_100_001, "deepseek-reasoner", "DeepSeek Reasoner", 131072, 16384, 1, 0, now),
            (990_101_003, 990_100_002, "qwen3-coder", "Qwen3 Coder", 262144, 32768, 1, 0, now),
            (990_101_004, 990_100_002, "codex-mini", "Codex Mini", 200000, 16000, 1, 0, now),
            (990_101_005, 990_100_003, "openai/gpt-5.2-codex", "GPT-5.2 Codex", 272000, 16000, 1, 0, now),
            (990_101_006, 990_100_003, "xai/grok-4", "Grok 4", 256000, 16000, 1, 0, now),
            (990_101_007, 990_100_003, "gemini/gemini-2.5-pro", "Gemini 2.5 Pro", 1000000, 32000, 1, 0, now),
            (990_101_008, 990_100_004, "openrouter/auto", "OpenRouter Auto", 128000, 16384, 0, 0, now),
        ),
    )

    for dynamic_id in ("demo-dyn-001", "demo-dyn-002", "demo-dyn-003", "demo-dyn-004"):
        connection.execute("DELETE FROM reply WHERE dynamic_id = ?", (dynamic_id,))
        connection.execute("DELETE FROM dynamic WHERE id = ?", (dynamic_id,))
    connection.execute(
        "DELETE FROM dynamic_source WHERE upper_id IN (?, ?, ?)",
        (990_010_101, 990_010_102, 990_010_103),
    )
    for source_id, upper_id, upper_name, slug in (
        (990_080_101, 990_010_101, "Orbit Lab", "orbit-lab"),
        (990_080_102, 990_010_102, "Pixel Forge", "pixel-forge"),
        (990_080_103, 990_010_103, "Night Transit", "night-transit"),
    ):
        connection.execute(
            """
            INSERT INTO dynamic_source (
                id, upper_id, upper_name, path, created_at, latest_dyn_at, sync_reply, enabled
            ) VALUES (?, ?, ?, ?, ?, ?, 1, 0)
            """,
            (
                source_id,
                upper_id,
                upper_name,
                f"{DEMO_PATH_PREFIX}dynamic/{slug}",
                older,
                now,
            ),
        )
    connection.executemany(
        """
        INSERT INTO dynamic (
            id, video_bvid, source_id, dyn_type, content, pics, stat, pub_ts,
            comment_type, comment_oid, location, raw, download_status, path, valid,
            rescan_reply, reply_sync_state, reply_last_attempt_at, reply_synced_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?, ?, ?, ?, 1, 0, NULL, ?, ?)
        """,
        (
            (
                "demo-dyn-001",
                "BVDEMO000001",
                990_080_101,
                "DYNAMIC_TYPE_AV",
                "冬季桌面观测站搭建记录，包含配置清单和夜景测试。",
                "[]",
                json.dumps({"comment": {"count": 12}, "like": {"count": 84}, "forward": {"count": 5}}),
                demo_created_at(4),
                "990050001",
                "上海",
                "{}",
                STATUS_COMPLETED,
                f"{DEMO_PATH_PREFIX}dynamic/orbit-lab/demo-dyn-001",
                now,
                now,
            ),
            (
                "demo-dyn-002",
                "BVDEMO000004",
                990_080_102,
                "DYNAMIC_TYPE_AV",
                "雨天街景调色参考，冬季低照度素材。",
                "[]",
                json.dumps({"comment": {"count": 9}, "like": {"count": 61}, "forward": {"count": 3}}),
                demo_created_at(8),
                "990050004",
                "杭州",
                "{}",
                STATUS_COMPLETED,
                f"{DEMO_PATH_PREFIX}dynamic/pixel-forge/demo-dyn-002",
                now,
                now,
            ),
            (
                "demo-dyn-003",
                None,
                990_080_103,
                "DYNAMIC_TYPE_DRAW",
                "本周排期调整，夜行交通素材延后发布。",
                json.dumps(["https://example.invalid/demo-night.webp"]),
                json.dumps({"comment": {"count": 4}, "like": {"count": 33}, "forward": {"count": 1}}),
                demo_created_at(18),
                "990050099",
                "北京",
                "{}",
                STATUS_COMPLETED,
                f"{DEMO_PATH_PREFIX}dynamic/night-transit/demo-dyn-003",
                now,
                now,
            ),
            (
                "demo-dyn-004",
                "BVDEMO000014",
                990_080_102,
                "DYNAMIC_TYPE_AV",
                "冬季海岸配色参考，适合作为收藏夹整理样例。",
                "[]",
                json.dumps({"comment": {"count": 18}, "like": {"count": 140}, "forward": {"count": 7}}),
                demo_created_at(26),
                "990050014",
                "青岛",
                "{}",
                STATUS_COMPLETED,
                f"{DEMO_PATH_PREFIX}dynamic/pixel-forge/demo-dyn-004",
                now,
                now,
            ),
        ),
    )
    connection.executemany(
        """
        INSERT OR REPLACE INTO reply (
            rpid, dynamic_id, parent_rpid, uname, avatar, content, images, ctime,
            raw, download_status, valid
        ) VALUES (?, ?, NULL, ?, '', ?, '[]', ?, '{}', ?, 1)
        """,
        (
            (990_090_001, "demo-dyn-001", "Lens Notes", "想看完整配置表", demo_created_at(3), STATUS_COMPLETED),
            (990_090_002, "demo-dyn-002", "Rain Map", "低照度对比很明显", demo_created_at(7), STATUS_COMPLETED),
            (990_090_003, "demo-dyn-004", "Shelf Watch", "冬季海岸那组值得留", demo_created_at(20), STATUS_COMPLETED),
        ),
    )

    connection.execute("DELETE FROM upper_stat WHERE upper_id BETWEEN 990010101 AND 990010103")
    connection.executemany(
        """
        INSERT INTO upper_stat (
            id, upper_id, name, sign, face, fan_count, follow_count, video_count,
            dynamic_video_count, total_video_count, view_count, like_count, recorded_at
        ) VALUES (?, ?, ?, ?, '', ?, 0, ?, 0, ?, ?, ?, ?)
        """,
        (
            (990_091_001, 990_010_101, "Orbit Lab", "夜间观测", 12_400, 24, 24, 1_080_000, 42_000, now),
            (990_091_002, 990_010_102, "Pixel Forge", "调色与合成", 22_800, 38, 38, 2_430_000, 91_000, now),
            (990_091_003, 990_010_103, "Night Transit", "城市交通影像", 8_600, 19, 19, 762_000, 31_500, older),
        ),
    )
    connection.execute("DELETE FROM video_stat WHERE id BETWEEN 990092001 AND 990092024")
    video_rows = connection.execute(
        "SELECT * FROM video WHERE bvid LIKE ? ORDER BY bvid",
        (f"{DEMO_BVID_PREFIX}%",),
    ).fetchall()
    video_stats = []
    for index, video in enumerate(video_rows, start=1):
        video_stats.append(
            (
                990_092_000 + index,
                video["bvid"],
                990_050_000 + index,
                video["upper_id"],
                video["name"],
                video["cover"],
                video["pubtime"],
                10_000 + index * 831,
                500 + index * 37,
                120 + index * 9,
                80 + index * 7,
                20 + index,
                10 + index,
                30 + index * 2,
                now,
            )
        )
    connection.executemany(
        """
        INSERT INTO video_stat (
            id, bvid, aid, upper_id, title, cover, pubtime, view_count, like_count,
            coin_count, favorite_count, share_count, reply_count, danmaku_count, recorded_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        """,
        video_stats,
    )
    connection.execute("DELETE FROM elec_stat WHERE upper_id BETWEEN 990010101 AND 990010103")
    connection.executemany(
        """
        INSERT INTO elec_stat (
            id, upper_id, show, state, total, upower_count_show, list_available, recorded_at
        ) VALUES (?, ?, 1, 1, ?, 1, ?, ?)
        """,
        (
            (990_093_001, 990_010_101, 240, 1, now),
            (990_093_002, 990_010_102, 580, 1, now),
            (990_093_003, 990_010_103, None, 0, older),
        ),
    )

    connection.execute(
        "DELETE FROM operator_message WHERE conversation_id = ?",
        (DEMO_OPERATOR_CONVERSATION_ID,),
    )
    for table in (
        "operator_candidate",
        "operator_rule",
        "operator_approval",
        "operator_artifact",
        "operator_usage",
        "operator_run",
    ):
        connection.execute(f"DELETE FROM {table} WHERE task_id = ?", (DEMO_OPERATOR_TASK_ID,))
    connection.execute("DELETE FROM operator_task WHERE id = ?", (DEMO_OPERATOR_TASK_ID,))
    connection.execute(
        "DELETE FROM operator_conversation WHERE id = ?",
        (DEMO_OPERATOR_CONVERSATION_ID,),
    )
    connection.execute(
        """
        INSERT INTO operator_conversation (
            id, title, task_id, status, summary, context_json, model_source_id,
            model_id, model_name, created_at, updated_at, last_message_at
        ) VALUES (?, ?, ?, 'active', ?, ?, 990100001, 'deepseek-chat', 'DeepSeek Chat', ?, ?, ?)
        """,
        (
            DEMO_OPERATOR_CONVERSATION_ID,
            "整理冬季参考素材",
            DEMO_OPERATOR_TASK_ID,
            "已生成候选预览，等待人工确认。",
            demo_context,
            older,
            now,
            now,
        ),
    )
    connection.execute(
        """
        INSERT INTO operator_task (
            id, conversation_id, title, mode, status, goal, context_json, rules_json,
            plan_json, folder_id, folder_name, model_source_id, model_id, model_name,
            created_at, updated_at, last_run_at
        ) VALUES (
            ?, ?, ?, 'favorite_maintenance', 'waiting_for_approval', ?, ?, ?, ?, ?, ?,
            990100001, 'deepseek-chat', 'DeepSeek Chat', ?, ?, ?
        )
        """,
        (
            DEMO_OPERATOR_TASK_ID,
            DEMO_OPERATOR_CONVERSATION_ID,
            "整理冬季参考素材",
            plan["goal"],
            demo_context,
            json.dumps(
                {
                    "folderId": 990_020_101,
                    "folderName": "Watch With Coffee",
                    "action": "remove",
                    "keywords": ["冬季", "参考"],
                    "exclusions": ["mid:990010107"],
                },
                ensure_ascii=False,
            ),
            json.dumps(plan, ensure_ascii=False),
            990_020_101,
            "Watch With Coffee",
            older,
            now,
            now,
        ),
    )
    connection.executemany(
        """
        INSERT INTO operator_message (
            id, conversation_id, role, content, metadata_json, token_count, created_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?)
        """,
        (
            (
                990_076_001,
                DEMO_OPERATOR_CONVERSATION_ID,
                "user",
                "清理 990020101 收藏夹里已经失效的冬季参考视频，不要动 Quiet Arcade。",
                demo_context,
                34,
                older,
            ),
            (
                990_076_002,
                DEMO_OPERATOR_CONVERSATION_ID,
                "assistant",
                "已生成收藏维护计划。规则：冬季、参考；排除：mid:990010107。下一步运行候选预览，写入前还会要求人工确认。",
                json.dumps({"plan": plan, "provider": "eta-fixture", "model": "deterministic-demo"}),
                63,
                now,
            ),
        ),
    )
    connection.execute(
        """
        INSERT INTO operator_run (
            id, task_id, status, phase, current, total, message, risk_state,
            cooldown_until, started_at, finished_at, created_at
        ) VALUES (?, ?, 'waiting_for_approval', 'preview_ready', 2, 2, ?, 'clear', NULL, ?, ?, ?)
        """,
        (
            DEMO_OPERATOR_RUN_ID,
            DEMO_OPERATOR_TASK_ID,
            "候选预览已生成，等待人工确认",
            now,
            now,
            now,
        ),
    )
    for kind, value in (
        ("folder", "990020101"),
        ("action", "remove"),
        ("keyword", "冬季"),
        ("keyword", "参考"),
        ("exclusion", "mid:990010107"),
    ):
        connection.execute(
            """
            INSERT INTO operator_rule (
                task_id, kind, value, source, active, created_at, updated_at
            ) VALUES (?, ?, ?, 'demo_fixture', 1, ?, ?)
            """,
            (DEMO_OPERATOR_TASK_ID, kind, value, older, now),
        )
    for index, bvid in enumerate(("BVDEMO000012", "BVDEMO000013"), start=1):
        video = demo_videos[bvid]
        aid = next(item[2] for item in video_stats if item[1] == bvid)
        evidence = {
            "frames": [
                {"label": "片头", "url": f"/operator-demo/{bvid.lower()}-1.webp"},
                {"label": "中段", "url": f"/operator-demo/{bvid.lower()}-2.webp"},
                {"label": "尾段", "url": f"/operator-demo/{bvid.lower()}-3.webp"},
            ],
            "cover": video["cover"],
            "ruleHits": 2 if index == 1 else 1,
            "liveFrameStatus": "local_fixture",
        }
        connection.execute(
            """
            INSERT INTO operator_candidate (
                id, task_id, run_id, aid, bvid, title, upper_id, upper_name,
                action, selected, score, reason, evidence_json, source_url, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'remove', 1, ?, ?, ?, ?, ?)
            """,
            (
                990_075_000 + index,
                DEMO_OPERATOR_TASK_ID,
                DEMO_OPERATOR_RUN_ID,
                aid,
                bvid,
                video["name"],
                video["upper_id"],
                video["upper_name"],
                0.92 if index == 1 else 0.74,
                f"命中 {2 if index == 1 else 1} 个已确认关键词；UP {video['upper_name']} 仅作为上传者元数据。",
                json.dumps(evidence, ensure_ascii=False),
                f"https://www.bilibili.com/video/{bvid}",
                now,
            ),
        )
    connection.execute(
        """
        INSERT INTO operator_approval (
            id, task_id, run_id, kind, status, summary, payload_json, decided_at, created_at
        ) VALUES (?, ?, ?, 'favorite_batch', 'pending', ?, ?, NULL, ?)
        """,
        (
            DEMO_OPERATOR_APPROVAL_ID,
            DEMO_OPERATOR_TASK_ID,
            DEMO_OPERATOR_RUN_ID,
            "2 个候选，动作 remove，目标收藏夹 Watch With Coffee。确认后仍需单独点击执行。",
            json.dumps(
                {
                    "folderId": 990_020_101,
                    "action": "remove",
                    "candidateCount": 2,
                    "batchSize": 5,
                }
            ),
            now,
        ),
    )
    connection.execute(
        """
        INSERT INTO operator_usage (
            id, conversation_id, task_id, run_id, provider, model,
            prompt_tokens, completion_tokens, total_tokens, cost_micros, created_at
        ) VALUES (?, ?, ?, ?, 'eta-fixture', 'deterministic-demo', 126, 48, 174, 0, ?)
        """,
        (
            990_077_001,
            DEMO_OPERATOR_CONVERSATION_ID,
            DEMO_OPERATOR_TASK_ID,
            DEMO_OPERATOR_RUN_ID,
            now,
        ),
    )
    artifact_content = {
        "plan": plan,
        "tools": [
            {
                "tool": "videos",
                "coverage": {"rowCount": 2, "truncated": False},
                "rows": [
                    {
                        "bvid": bvid,
                        "title": demo_videos[bvid]["name"],
                        "valid": bool(demo_videos[bvid]["valid"]),
                        "deletedAt": demo_videos[bvid]["deleted_at"],
                    }
                    for bvid in ("BVDEMO000012", "BVDEMO000013")
                ],
            },
            {
                "tool": "upper_stats",
                "coverage": {"rowCount": 2, "truncated": False},
                "aggregates": {"comparison": [{"upperId": 990_010_101, "fanDelta": 320}]},
            },
        ],
    }
    connection.execute(
        """
        INSERT INTO operator_artifact (
            id, task_id, run_id, kind, title, content_type, content, created_at
        ) VALUES (?, ?, ?, 'analysis', 'Operator 分析结果', 'application/json', ?, ?)
        """,
        (
            DEMO_OPERATOR_ARTIFACT_ID,
            DEMO_OPERATOR_TASK_ID,
            DEMO_OPERATOR_RUN_ID,
            json.dumps(artifact_content, ensure_ascii=False),
            now,
        ),
    )


def seed_database(connection: sqlite3.Connection) -> None:
    validate_schema(connection)
    with connection:
        submission_ids = seed_submissions(connection)
        favorite_ids = seed_favorites(connection)
        collection_ids = seed_collections(connection)
        watch_later_ids = seed_watch_later(connection)
        seed_videos(
            connection,
            submission_ids,
            favorite_ids,
            collection_ids,
            watch_later_ids["watch-later"],
            {source.slug: source for source in DEMO_SUBMISSIONS},
        )
        seed_operator_data(connection)


def absolutize_demo_paths(connection: sqlite3.Connection, database: Path) -> None:
    """Keep demo paths absolute so the production path validator accepts real UI saves."""
    root = (database.resolve().parent / "__bili_eye_demo__").as_posix() + "/"
    with connection:
        for table, column in (
            ("submission", "path"),
            ("favorite", "path"),
            ("collection", "path"),
            ("watch_later", "path"),
            ("video", "path"),
            ("dynamic_source", "path"),
            ("dynamic", "path"),
        ):
            connection.execute(
                f"UPDATE {table} SET {column} = replace({column}, ?, ?) WHERE {column} LIKE ?",
                (DEMO_PATH_PREFIX, root, f"{DEMO_PATH_PREFIX}%"),
            )


def clean_database(connection: sqlite3.Connection) -> dict[str, int]:
    validate_schema(connection)
    like_pattern = f"%{DEMO_PATH_PREFIX}%"
    bvid_pattern = f"{DEMO_BVID_PREFIX}%"
    counts: dict[str, int] = {}
    with connection:
        cursor = connection.execute(
            "DELETE FROM operator_model WHERE source_id BETWEEN 990100001 AND 990100004"
        )
        counts["operator_model"] = cursor.rowcount
        cursor = connection.execute(
            "DELETE FROM operator_model_source WHERE id BETWEEN 990100001 AND 990100004"
        )
        counts["operator_model_source"] = cursor.rowcount
        cursor = connection.execute(
            "DELETE FROM operator_message WHERE conversation_id = ?",
            (DEMO_OPERATOR_CONVERSATION_ID,),
        )
        counts["operator_message"] = cursor.rowcount
        for table in (
            "operator_candidate",
            "operator_rule",
            "operator_approval",
            "operator_artifact",
            "operator_usage",
            "operator_run",
        ):
            cursor = connection.execute(f"DELETE FROM {table} WHERE task_id = ?", (DEMO_OPERATOR_TASK_ID,))
            counts[table] = cursor.rowcount
        cursor = connection.execute("DELETE FROM operator_task WHERE id = ?", (DEMO_OPERATOR_TASK_ID,))
        counts["operator_task"] = cursor.rowcount
        cursor = connection.execute(
            "DELETE FROM operator_conversation WHERE id = ?",
            (DEMO_OPERATOR_CONVERSATION_ID,),
        )
        counts["operator_conversation"] = cursor.rowcount
        for dynamic_id in ("demo-dyn-001", "demo-dyn-002", "demo-dyn-003", "demo-dyn-004"):
            connection.execute("DELETE FROM reply WHERE dynamic_id = ?", (dynamic_id,))
            connection.execute("DELETE FROM dynamic WHERE id = ?", (dynamic_id,))
        connection.execute(
            "DELETE FROM dynamic_source WHERE upper_id IN (?, ?, ?)",
            (990_010_101, 990_010_102, 990_010_103),
        )
        connection.execute("DELETE FROM upper_stat WHERE upper_id BETWEEN 990010101 AND 990010103")
        connection.execute("DELETE FROM video_stat WHERE id BETWEEN 990092001 AND 990092024")
        connection.execute("DELETE FROM elec_stat WHERE upper_id BETWEEN 990010101 AND 990010103")
        if fetch_one(
            connection,
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'page'",
            (),
        ):
            cursor = connection.execute(
                "DELETE FROM page WHERE video_id IN (SELECT id FROM video WHERE path LIKE ?)",
                (like_pattern,),
            )
            counts["page"] = cursor.rowcount
        cursor = connection.execute(
            "DELETE FROM video_availability WHERE bvid LIKE ?",
            (bvid_pattern,),
        )
        counts["video_availability"] = cursor.rowcount
        cursor = connection.execute("DELETE FROM video WHERE path LIKE ?", (like_pattern,))
        counts["video"] = cursor.rowcount
        cursor = connection.execute("DELETE FROM submission WHERE path LIKE ?", (like_pattern,))
        counts["submission"] = cursor.rowcount
        cursor = connection.execute("DELETE FROM favorite WHERE path LIKE ?", (like_pattern,))
        counts["favorite"] = cursor.rowcount
        cursor = connection.execute("DELETE FROM collection WHERE path LIKE ?", (like_pattern,))
        counts["collection"] = cursor.rowcount
        cursor = connection.execute("DELETE FROM watch_later WHERE path LIKE ?", (like_pattern,))
        counts["watch_later"] = cursor.rowcount
    return counts


def report_seed(connection: sqlite3.Connection) -> None:
    demo_like = f"%{DEMO_PATH_PREFIX}%"
    submission_count = connection.execute("SELECT COUNT(*) FROM submission WHERE path LIKE ?", (demo_like,)).fetchone()[0]
    favorite_count = connection.execute("SELECT COUNT(*) FROM favorite WHERE path LIKE ?", (demo_like,)).fetchone()[0]
    collection_count = connection.execute("SELECT COUNT(*) FROM collection WHERE path LIKE ?", (demo_like,)).fetchone()[0]
    watch_later_count = connection.execute(
        "SELECT COUNT(*) FROM watch_later WHERE path LIKE ?", (demo_like,)
    ).fetchone()[0]
    video_count = connection.execute("SELECT COUNT(*) FROM video WHERE path LIKE ?", (demo_like,)).fetchone()[0]
    hidden_count = connection.execute(
        "SELECT COUNT(*) FROM submission WHERE path LIKE ? AND hidden = 1", (demo_like,)
    ).fetchone()[0]
    operator_candidate_count = connection.execute(
        "SELECT COUNT(*) FROM operator_candidate WHERE task_id = ?",
        (DEMO_OPERATOR_TASK_ID,),
    ).fetchone()[0]
    operator_dynamic_count = connection.execute(
        "SELECT COUNT(*) FROM dynamic WHERE id LIKE 'demo-dyn-%'"
    ).fetchone()[0]
    operator_model_source_count = connection.execute(
        "SELECT COUNT(*) FROM operator_model_source WHERE id BETWEEN 990100001 AND 990100004"
    ).fetchone()[0]
    state_rows = connection.execute(
        """
        SELECT
            SUM(CASE WHEN valid = 1 AND should_download = 1 AND (download_status & 0x3ffff) = 0 AND deleted_at IS NULL THEN 1 ELSE 0 END),
            SUM(CASE WHEN valid = 1 AND should_download = 1 AND (download_status & 0x3ffff) <> 0 AND (download_status & 0x3ffff) <> 0x3ffff AND deleted_at IS NULL THEN 1 ELSE 0 END),
            SUM(CASE WHEN valid = 1 AND should_download = 1 AND (download_status & 0x3ffff) = 0x3ffff AND deleted_at IS NULL THEN 1 ELSE 0 END),
            SUM(CASE WHEN valid = 1 AND should_download = 0 AND deleted_at IS NULL THEN 1 ELSE 0 END),
            SUM(CASE WHEN valid = 0 AND should_download = 1 AND deleted_at IS NULL THEN 1 ELSE 0 END),
            SUM(CASE WHEN deleted_at IS NOT NULL THEN 1 ELSE 0 END)
        FROM video
        WHERE path LIKE ?
        """,
        (demo_like,),
    ).fetchone()
    state_labels = ("waiting", "failed", "completed", "skipped", "invalid", "deleted")
    states = ", ".join(f"{label}={value}" for label, value in zip(state_labels, state_rows))
    print(
        "Seeded demo data: "
        f"submissions={submission_count} (hidden={hidden_count}), "
        f"favorites={favorite_count}, collections={collection_count}, "
        f"watch_later={watch_later_count}, videos={video_count}, "
        f"operator_candidates={operator_candidate_count}, dynamics={operator_dynamic_count}, "
        f"model_sources={operator_model_source_count}; {states}"
    )


def main() -> int:
    args = parse_args()
    db_path = args.db.expanduser().resolve()
    if not db_path.parent.exists():
        db_path.parent.mkdir(parents=True, exist_ok=True)
    if not db_path.exists():
        raise SeedError(f"database does not exist: {db_path}; run the app migrations first")

    connection = sqlite3.connect(db_path)
    connection.row_factory = sqlite3.Row
    try:
        connection.execute("PRAGMA foreign_keys = ON")
        if args.clean:
            counts = clean_database(connection)
            print(f"Cleaned demo data from {db_path}: " + ", ".join(f"{key}={value}" for key, value in counts.items()))
        else:
            seed_database(connection)
            absolutize_demo_paths(connection, db_path)
            report_seed(connection)
            print(f"Database: {db_path}")
    except (SeedError, sqlite3.Error, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    finally:
        connection.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
