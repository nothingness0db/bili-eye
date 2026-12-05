#!/usr/bin/env python3
"""Configure an isolated bili-eye demo database without exposing credentials."""

from __future__ import annotations

import argparse
import json
import secrets
import sqlite3
from pathlib import Path


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("--db", required=True, type=Path)
    parser.add_argument("--api-port", required=True, type=int)
    parser.add_argument("--config-source", type=Path)
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    connection = sqlite3.connect(args.db)
    try:
        row = connection.execute("SELECT id, data FROM config ORDER BY id DESC LIMIT 1").fetchone()
        if row is None:
            raise RuntimeError("isolated demo database has no config row")

        config_id, raw = row
        try:
            config = json.loads(raw)
        except json.JSONDecodeError:
            if args.config_source is None:
                raise RuntimeError("config row is not valid JSON; pass --config-source with a clean database")
            source = sqlite3.connect(args.config_source)
            try:
                source_row = source.execute(
                    "SELECT data FROM config ORDER BY id DESC LIMIT 1"
                ).fetchone()
            finally:
                source.close()
            if source_row is None:
                raise RuntimeError("config source has no config row")
            config = json.loads(source_row[0])
        token = secrets.token_urlsafe(24)
        config["auth_token"] = token
        config["bind_address"] = f"127.0.0.1:{args.api_port}"
        config["interval"] = 2_147_483_647
        config["auto_delete_scan"]["enabled"] = False

        with connection:
            connection.execute(
                "UPDATE config SET data = ? WHERE id = ?",
                (json.dumps(config, ensure_ascii=False, separators=(",", ":")), config_id),
            )
        print(json.dumps({"auth_token": token, "bind_address": config["bind_address"]}))
    finally:
        connection.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
