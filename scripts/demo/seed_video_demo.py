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
DEMO_NOW = datetime(2026, 12, 5, 9, 30, 0)

STATUS_OK = 7
STATUS_COMPLETED = (1 << 31) | 0x7FFF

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
    },
    "watch_later": {
        "id",
        "path",
        "created_at",
        "latest_row_at",
        "rule",
        "filter_option",
        "enabled",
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
    DemoVideo("BVDEMO000012", "A slow walk through the market", "favorite", "watch-with-coffee", "waiting", 34),
    DemoVideo("BVDEMO000013", "Deleted weekend recommendation", "favorite", "watch-with-coffee", "deleted", 38),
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
    if not path.startswith(DEMO_PATH_PREFIX):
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
        return pack_status((0, 0, 0, 0, 0)), 1, None, 1
    if state == "failed":
        return pack_status((4, STATUS_OK, 0, 0, 0)), 1, None, 1
    if state == "skipped":
        return pack_status((0, 0, 0, 0, 0)), 1, None, 0
    if state == "invalid":
        return pack_status((0, 0, 0, 0, 0)), 0, None, 1
    if state == "deleted":
        return pack_status((0, 0, 0, 0, 0)), 0, demo_created_at(24), 1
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


def clean_database(connection: sqlite3.Connection) -> dict[str, int]:
    validate_schema(connection)
    like_pattern = f"{DEMO_PATH_PREFIX}%"
    bvid_pattern = f"{DEMO_BVID_PREFIX}%"
    counts: dict[str, int] = {}
    with connection:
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
    submission_count = connection.execute("SELECT COUNT(*) FROM submission WHERE path LIKE ?", (f"{DEMO_PATH_PREFIX}%",)).fetchone()[0]
    favorite_count = connection.execute("SELECT COUNT(*) FROM favorite WHERE path LIKE ?", (f"{DEMO_PATH_PREFIX}%",)).fetchone()[0]
    collection_count = connection.execute("SELECT COUNT(*) FROM collection WHERE path LIKE ?", (f"{DEMO_PATH_PREFIX}%",)).fetchone()[0]
    watch_later_count = connection.execute(
        "SELECT COUNT(*) FROM watch_later WHERE path LIKE ?", (f"{DEMO_PATH_PREFIX}%",)
    ).fetchone()[0]
    video_count = connection.execute("SELECT COUNT(*) FROM video WHERE path LIKE ?", (f"{DEMO_PATH_PREFIX}%",)).fetchone()[0]
    hidden_count = connection.execute(
        "SELECT COUNT(*) FROM submission WHERE path LIKE ? AND hidden = 1", (f"{DEMO_PATH_PREFIX}%",)
    ).fetchone()[0]
    state_rows = connection.execute(
        """
        SELECT
            SUM(CASE WHEN valid = 1 AND should_download = 1 AND (download_status & 0x7fff) = 0 AND deleted_at IS NULL THEN 1 ELSE 0 END),
            SUM(CASE WHEN valid = 1 AND should_download = 1 AND (download_status & 0x7fff) <> 0 AND (download_status & 0x7fff) <> 0x7fff AND deleted_at IS NULL THEN 1 ELSE 0 END),
            SUM(CASE WHEN valid = 1 AND should_download = 1 AND (download_status & 0x7fff) = 0x7fff AND deleted_at IS NULL THEN 1 ELSE 0 END),
            SUM(CASE WHEN valid = 1 AND should_download = 0 AND deleted_at IS NULL THEN 1 ELSE 0 END),
            SUM(CASE WHEN valid = 0 AND should_download = 1 AND deleted_at IS NULL THEN 1 ELSE 0 END),
            SUM(CASE WHEN deleted_at IS NOT NULL THEN 1 ELSE 0 END)
        FROM video
        WHERE path LIKE ?
        """,
        (f"{DEMO_PATH_PREFIX}%",),
    ).fetchone()
    state_labels = ("waiting", "failed", "completed", "skipped", "invalid", "deleted")
    states = ", ".join(f"{label}={value}" for label, value in zip(state_labels, state_rows))
    print(
        "Seeded demo data: "
        f"submissions={submission_count} (hidden={hidden_count}), "
        f"favorites={favorite_count}, collections={collection_count}, "
        f"watch_later={watch_later_count}, videos={video_count}; {states}"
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
