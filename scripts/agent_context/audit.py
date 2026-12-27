#!/usr/bin/env python3
"""Mechanical guardrails for agent-facing repository instructions."""

from __future__ import annotations

import argparse
import csv
import json
import re
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
MINIMAL_FIXTURE = ROOT / "docs" / "agent-context" / "conditions" / "C-minimal.md"
INVENTORY = ROOT / "docs" / "agent-context" / "inventory.csv"
STATEMENTS = ROOT / "docs" / "agent-context" / "statements.csv"
CATEGORIES = {
    "复述代码或类型",
    "可机械强制",
    "无法进一步简化的判断性内容",
}
DESTINATIONS = {
    "删除",
    "检查器",
    "测试",
    "类型",
    "保留",
    "检查器/测试",
    "用户文档",
    "排除",
}


def read(relative: str) -> str:
    return (ROOT / relative).read_text(encoding="utf-8")


def check(condition: bool, label: str, detail: str, results: list[dict[str, object]]) -> None:
    results.append({"check": label, "ok": condition, "detail": detail})


def instruction_files() -> list[str]:
    found: list[str] = []
    for path in ROOT.rglob("*"):
        if not path.is_file() or any(
            part in {".git", "target", "node_modules"} for part in path.parts
        ):
            continue
        relative = path.relative_to(ROOT).as_posix()
        if path.name in {"AGENTS.md", "SKILL.md"}:
            found.append(relative)
        elif path.suffix == ".mdc" and ".cursor" in path.parts:
            found.append(relative)
    return sorted(found)


def load_csv(path: Path) -> list[dict[str, str]]:
    with path.open(encoding="utf-8", newline="") as handle:
        return list(csv.DictReader(handle))


def run_checks() -> list[dict[str, object]]:
    results: list[dict[str, object]] = []

    agents = MINIMAL_FIXTURE.read_text(encoding="utf-8")
    size = len(agents.encode("utf-8"))
    check(
        size <= 600,
        "minimal-fixture-size",
        f"{size} bytes (limit 600)",
        results,
    )
    check(
        all(marker in agents for marker in ["本地夹具", "不得削弱", "离线对比证据"]),
        "minimal-fixture-intent",
        "contains the two non-generic safety judgments",
        results,
    )
    check("```" not in agents, "minimal-fixture-no-commands", "no embedded command blocks", results)

    if (ROOT / ".git").exists():
        tracked = subprocess.check_output(["git", "ls-files", "--", "AGENTS.md"], cwd=ROOT)
        ignored = subprocess.run(["git", "check-ignore", "-q", "--", "AGENTS.md"], cwd=ROOT)
        check(not tracked and ignored.returncode == 0, "local-instructions", "AGENTS.md must be ignored and untracked", results)

    discovered = [path for path in instruction_files() if path != "AGENTS.md"]
    check(
        not discovered,
        "instruction-file-registry",
        f"found: {discovered}",
        results,
    )

    constant_checks = {
        "reply-400ms": (
            "const REPLY_REQUEST_INTERVAL: Duration = Duration::from_millis(400);"
            in read("crates/bili_sync/src/bilibili/reply.rs")
        ),
        "dynamic-250ms": (
            "const DYNAMIC_FEED_INTERVAL: Duration = Duration::from_millis(250);"
            in read("crates/bili_sync/src/bilibili/dynamic.rs")
        ),
        "global-250ms-4": (
            re.search(
                r"rate_limit: Some\(RateLimit \{\s*limit: 4,\s*duration: 250,\s*\}\)",
                read("crates/bili_sync/src/config/item.rs"),
            )
            is not None
        ),
        "reply-budget-50": (
            "const MAX_REPLY_REQUESTS_PER_ROUND: usize = 50;"
            in read("crates/bili_sync/src/workflow_dynamic.rs")
        ),
        "new-per-round-20": (
            "const MAX_NEW_PER_ROUND: usize = 20;"
            in read("crates/bili_sync/src/workflow_dynamic.rs")
        ),
        "rescan-per-round-5": (
            "const MAX_RESCAN_PER_ROUND: usize = 5;"
            in read("crates/bili_sync/src/workflow_dynamic.rs")
        ),
        "video-sample-400ms": (
            "tokio::time::sleep(Duration::from_millis(400)).await;"
            in read("crates/bili_sync/src/video_stats.rs")
        ),
    }
    for label, ok in constant_checks.items():
        check(ok, f"throttle-{label}", "source constant matches the frozen contract", results)

    deletion_source = read("crates/bili_sync/src/bilibili/error.rs")
    check(
        "-404 | 62012 | 62002" in deletion_source
        and '(62012, "62012", true, false)' in deletion_source
        and '(62012, "当前稿件up主设置为仅自见", true, false)' in deletion_source
        and '(62012, "稿件已删除", true, true)' in deletion_source,
        "deletion-classification",
        "62002 is unavailable and 62012 requires explicit deletion evidence",
        results,
    )

    stats = read("crates/bili_sync/src/video_stats.rs")
    check(
        "Duration::from_secs(600)" in stats and "times.len() >= 3" in stats
        and "overdue_rechecks_share_a_sliding_budget" in stats
        and "allow_auto_recheck(retry_at)" in read("crates/bili_sync/src/workflow.rs"),
        "visibility-recheck-budget",
        "automatic rechecks share three slots per ten minutes",
        results,
    )

    design = read("docs/design.md")
    check(
        "如果遇到 -404" not in design,
        "stale-design-removed",
        "obsolete single-code deletion prose is absent",
        results,
    )
    check(
        not (ROOT / "docs" / "frontend.md").exists(),
        "duplicate-frontend-page-removed",
        "docs/frontend.md is absent",
        results,
    )
    check(
        "/frontend" not in read("docs/.vitepress/config.mts"),
        "docs-nav-clean",
        "navigation has no removed frontend page",
        results,
    )

    workflow = read(".github/workflows/pr-check.yaml")
    required_ci = [
        "python3 scripts/agent_context/audit.py --check",
        "bun run lint",
        "bun run check",
        "bun test",
        "bun run docs:build",
        "cargo test",
        "cargo clippy -- -D warnings",
    ]
    for command in required_ci:
        check(command in workflow, f"ci-{command}", "required command is present", results)

    readme = read("README.md")
    check("bun install --frozen-lockfile" in readme, "readme-package-manager", "Bun is canonical", results)
    check("just check" in readme, "readme-check-command", "canonical check command is documented", results)

    check(INVENTORY.exists(), "inventory-exists", str(INVENTORY.relative_to(ROOT)), results)
    check(STATEMENTS.exists(), "statements-exist", str(STATEMENTS.relative_to(ROOT)), results)
    if INVENTORY.exists():
        rows = load_csv(INVENTORY)
        paths_exist = all(
            (ROOT / row["path"]).exists()
            for row in rows
            if row["status"] not in {"deleted", "absent"}
        )
        check(paths_exist, "inventory-paths", "all non-deleted paths exist", results)
    if STATEMENTS.exists():
        rows = load_csv(STATEMENTS)
        check(
            all(row["classification"] in CATEGORIES for row in rows),
            "statement-categories",
            "all statement categories are registered",
            results,
        )
        check(
            all(row["destination"] in DESTINATIONS for row in rows),
            "statement-destinations",
            "all destinations are registered",
            results,
        )

    return results


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    if not args.check:
        parser.error("--check is required")
    results = run_checks()
    failed = [result for result in results if not result["ok"]]
    if args.json:
        print(json.dumps({"ok": not failed, "checks": results}, ensure_ascii=False, indent=2))
    else:
        for result in results:
            print(f"{'OK' if result['ok'] else 'FAIL'} {result['check']}: {result['detail']}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
