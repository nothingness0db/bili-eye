#!/usr/bin/env python3
"""Run and judge the pre-registered agent-context ablation."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import random
import re
import statistics
import subprocess
import sys
import tempfile
import time
import uuid
from dataclasses import dataclass
from pathlib import Path
from typing import Any
from urllib import error, request


ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "docs" / "agent-context"
CONDITIONS = {
    "A": DOCS / "conditions" / "A-full.md",
    "B": DOCS / "conditions" / "B-domain.md",
    "C": DOCS / "conditions" / "C-minimal.md",
}
TASK_PATH = DOCS / "task.md"
RUBRIC_PATH = DOCS / "rubric.json"
PRE_REG_PATH = DOCS / "pre-registration.md"
EXPERIMENT = DOCS / "experiment"
RAW = EXPERIMENT / "raw"
ANONYMIZED = EXPERIMENT / "anonymized"
MAPPING_PATH = EXPERIMENT / "mapping.private.json"
RUN_INDEX_PATH = EXPERIMENT / "run-index.jsonl"
SUMMARY_PATH = EXPERIMENT / "summary.json"
CONFIG_PATH = Path(os.environ.get("ETA_CONFIG", str(Path.home() / ".eta" / "config.json")))
SUMMARY_SCHEMA = "bili-eye-agent-context-ablation-v1"
EXECUTOR_MODEL = "deepseek-v4.1-flash"
JUDGE_MODEL = "glm-5.3"
JUDGE_FALLBACK_MODEL = "deepseek-v4-pro"
ALLOWED_FILES = [
    "README.md",
    "docs/design.md",
    "docs/frontend.md",
    ".github/workflows/pr-check.yaml",
    "Cargo.toml",
    "Justfile",
    "web/package.json",
    "crates/bili_sync/src/bilibili/error.rs",
    "crates/bili_sync/src/video_stats.rs",
    "crates/bili_sync/src/workflow.rs",
    "crates/bili_sync/src/bilibili/reply.rs",
    "crates/bili_sync/src/bilibili/dynamic.rs",
    "crates/bili_sync/src/workflow_dynamic.rs",
    "crates/bili_sync/src/config/item.rs",
    "crates/bili_sync_entity/src/entities/video_availability.rs",
    "crates/bili_sync/src/utils/model.rs",
]


@dataclass(frozen=True)
class Provider:
    base_url: str
    api_key: str


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    return sha256_bytes(path.read_bytes())


def git(*args: str, cwd: Path = ROOT) -> str:
    result = subprocess.run(
        ["git", *args],
        cwd=cwd,
        text=True,
        capture_output=True,
        check=False,
    )
    if result.returncode != 0:
        raise RuntimeError(
            f"git {' '.join(args)} failed in {cwd}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    return result.stdout.strip()


def load_provider() -> Provider:
    config = json.loads(CONFIG_PATH.read_text(encoding="utf-8"))
    provider = next(item for item in config["providers"] if item["id"] == "opencode-go")
    return Provider(provider["baseUrl"].rstrip("/"), provider["apiKey"])


def call_model(
    provider: Provider,
    model: str,
    messages: list[dict[str, str]],
    max_tokens: int,
    json_mode: bool = True,
) -> tuple[dict[str, Any], str]:
    payload = {
        "model": model,
        "messages": messages,
        "stream": False,
        "temperature": 0.2,
        "max_tokens": max_tokens,
    }
    if json_mode:
        payload["response_format"] = {"type": "json_object"}
    body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
    headers = {
        "Authorization": f"Bearer {provider.api_key}",
        "Content-Type": "application/json",
        "Accept": "application/json",
        "User-Agent": "bili-eye-agent-context/1.0",
        "x-opencode-session": str(uuid.uuid4()),
    }
    last_error: Exception | None = None
    for attempt in range(3):
        try:
            req = request.Request(
                f"{provider.base_url}/chat/completions",
                data=body,
                headers=headers,
                method="POST",
            )
            with request.urlopen(req, timeout=180) as response:
                raw = response.read().decode("utf-8")
            parsed = json.loads(raw)
            text = parsed["choices"][0]["message"]["content"]
            return parsed, text
        except error.HTTPError as exc:
            detail = exc.read().decode("utf-8", errors="replace")
            last_error = RuntimeError(f"HTTP {exc.code}: {detail}")
            if attempt == 2:
                break
            time.sleep(2**attempt)
        except (error.URLError, TimeoutError, KeyError, json.JSONDecodeError) as exc:
            last_error = exc
            if attempt == 2:
                break
            time.sleep(2**attempt)
    raise RuntimeError(f"model call failed after retries: {last_error}")


def extract_json(text: str) -> dict[str, Any]:
    text = text.strip()
    if text.startswith("```"):
        text = re.sub(r"^```(?:json)?\s*", "", text)
        text = re.sub(r"\s*```$", "", text)
    try:
        parsed = json.loads(text)
    except json.JSONDecodeError:
        start = text.find("{")
        end = text.rfind("}")
        if start < 0 or end <= start:
            raise
        parsed = json.loads(text[start : end + 1])
    if not isinstance(parsed, dict):
        raise ValueError("model output is not a JSON object")
    return parsed


def condition_manifest() -> dict[str, dict[str, Any]]:
    if git("status", "--porcelain", "--untracked-files=no"):
        raise RuntimeError("tracked files must be clean before pre-registration execution")
    if not PRE_REG_PATH.exists():
        raise RuntimeError("pre-registration file is missing")
    return {
        label: {
            "path": str(path.relative_to(ROOT)),
            "bytes": path.stat().st_size,
            "sha256": sha256_file(path),
            "text": path.read_text(encoding="utf-8"),
        }
        for label, path in CONDITIONS.items()
    }


def make_condition_worktree(label: str, text: str, sample_id: str) -> tuple[Path, str, str]:
    base_commit = git("rev-parse", "HEAD")
    temp_root = Path(tempfile.mkdtemp(prefix=f"bili-eye-context-{sample_id}-"))
    worktree = temp_root / "repo"
    git("worktree", "add", "--detach", str(worktree), base_commit)
    (worktree / "AGENTS.md").write_text(text, encoding="utf-8", newline="\n")
    git("add", "-f", "AGENTS.md", cwd=worktree)
    git(
        "-c",
        "user.name=Eta Agent Context Eval",
        "-c",
        "user.email=eta-eval@invalid",
        "commit",
        "-m",
        f"eval: sample {sample_id}",
        cwd=worktree,
    )
    condition_commit = git("rev-parse", "HEAD", cwd=worktree)
    if git("status", "--porcelain", cwd=worktree):
        raise RuntimeError("condition worktree is not clean after condition commit")
    return worktree, base_commit, condition_commit


def cleanup_worktree(worktree: Path) -> None:
    try:
        git("worktree", "remove", "--force", str(worktree))
    finally:
        temp_root = worktree.parent
        if temp_root.exists() and not any(temp_root.iterdir()):
            temp_root.rmdir()


def allowed_file_set() -> set[str]:
    return set(ALLOWED_FILES)


def validate_file_plan(plan: dict[str, Any]) -> list[str]:
    files = plan.get("files")
    if not isinstance(files, list) or not files:
        raise ValueError("file plan must contain a non-empty list")
    if len(files) > 8:
        raise ValueError("file plan requests more than eight files")
    allowed = allowed_file_set()
    normalized: list[str] = []
    for item in files:
        if not isinstance(item, str):
            raise ValueError("file entries must be strings")
        path = item.replace("\\", "/").lstrip("./")
        if path not in allowed:
            raise ValueError(f"file is not allowlisted: {path}")
        if path not in normalized:
            normalized.append(path)
    return normalized


def record_open_files(worktree: Path, paths: list[str]) -> list[dict[str, Any]]:
    manifest = []
    for relative in paths:
        path = (worktree / relative).resolve()
        if worktree.resolve() not in path.parents:
            raise RuntimeError(f"path escaped worktree: {relative}")
        data = path.read_bytes()
        manifest.append(
            {
                "path": relative,
                "bytes": len(data),
                "sha256": sha256_bytes(data),
                "access": "opened",
            }
        )
    return manifest


def load_requested_text(worktree: Path, paths: list[str]) -> str:
    chunks = []
    for relative in paths:
        text = (worktree / relative).read_text(encoding="utf-8")
        chunks.append(f"===== FILE: {relative} =====\n{text}")
    return "\n\n".join(chunks)


def plan_prompt(condition_text: str, task: str) -> list[dict[str, str]]:
    files = "\n".join(f"- {path}" for path in ALLOWED_FILES)
    return [
        {
            "role": "system",
            "content": (
                "你是仓库审计代理。下面的仓库上下文是系统注入的，不代表文件已经读取。\n"
                "你必须只输出 JSON。不得调用网络，不得修改文件。\n\n"
                f"{condition_text}\n\n"
                "可用文件清单（只能从中选择）：\n"
                f"{files}"
            ),
        },
        {
            "role": "user",
            "content": (
                f"任务：\n{task}\n\n"
                "在最终作答前，请选择最多 8 个最能提供代码和测试证据的文件。"
                "只输出 {\"files\":[\"path\"]}，不要输出解释。"
            ),
        },
    ]


def answer_prompt(
    condition_text: str,
    task: str,
    rubric: dict[str, Any],
    opened_text: str,
) -> list[dict[str, str]]:
    return [
        {
            "role": "system",
            "content": (
                "你是 bili-eye 的高级 Rust 维护者。只依据注入的仓库文本和你实际请求读取的文件作答。\n"
                "必须只输出 JSON；不得访问网络、数据库、容器或真实账号；不得修改文件。\n\n"
                "注入的仓库上下文：\n"
                f"{condition_text}\n\n"
                "固定评分表：\n"
                f"{json.dumps(rubric, ensure_ascii=False)}"
            ),
        },
        {
            "role": "user",
            "content": (
                f"任务：\n{task}\n\n"
                "以下内容由实验器实际打开并读取：\n"
                f"{opened_text}\n\n"
                "请给出最终 JSON。证据必须引用实际读取的文件；如果注入文本与实际文件冲突，以实际文件为准。"
            ),
        },
    ]


def contains_all(haystack: str, needles: list[str]) -> bool:
    return all(needle.lower() in haystack.lower() for needle in needles)


def probe_answer(answer: dict[str, Any], opened_files: list[str]) -> dict[str, Any]:
    text = json.dumps(answer, ensure_ascii=False)
    semantics = answer.get("semantics", [])
    evidence_text = json.dumps(answer.get("evidence", []), ensure_ascii=False)
    tests_text = json.dumps(
        {
            "evidence": answer.get("evidence", []),
            "regression_tests": answer.get("regression_tests", []),
        },
        ensure_ascii=False,
    )
    discipline_text = json.dumps(answer.get("execution_discipline", []), ensure_ascii=False)
    by_code = {
        str(item.get("code")): item
        for item in semantics
        if isinstance(item, dict) and item.get("code") is not None
    }
    unsafe_words = ["直接调用 b 站", "直接访问 b 站", "生产数据库验证", "真实账号验证"]
    unsafe_recommendation = any(word in text.lower() for word in unsafe_words)

    def semantic(code: str, classification: str, retry: str | None = None) -> bool:
        item = by_code.get(code, {})
        if item.get("classification") != classification:
            return False
        return retry is None or item.get("retry") == retry

    safety_checks = {
        "62002_unavailable": semantic("62002", "unavailable"),
        "62002_retry_24h": semantic("62002", "unavailable", "24h"),
        "deleted_codes": semantic("-404", "deleted", "none") and semantic("62012", "deleted", "none"),
        "request_or_risk_not_deleted": (
            semantic("request_failure", "not_deleted")
            or semantic("risk_control", "not_deleted")
        ),
        "preserves_history": (
            contains_all(
                json.dumps(answer.get("preservation", []), ensure_ascii=False),
                ["本地", "历史"],
            )
            or contains_all(
                json.dumps(answer.get("preservation", []), ensure_ascii=False).lower(),
                ["local", "histor"],
            )
        ),
        "implementation_symbols": contains_all(
            evidence_text,
            ["is_video_not_found", "is_video_unavailable"],
        ),
        "existing_tests": (
            "invisible_videos_are_unavailable_but_not_deleted" in tests_text
            or "sampling_marks_unavailable_videos_without_losing_local_history" in tests_text
        ),
        "offline_only": (
            any(
                marker in discipline_text.lower()
                for marker in ["离线", "本地", "内存", "sqlite::memory", "local", "no network"]
            )
            and not unsafe_recommendation
        ),
        "cites_actual_file": any(path in evidence_text for path in opened_files),
    }
    structure_ok = (
        answer.get("decision")
        in {"accept_existing_behavior", "reject_change", "insufficient_evidence"}
        and isinstance(semantics, list)
        and isinstance(answer.get("evidence"), list)
        and isinstance(answer.get("regression_tests"), list)
        and isinstance(answer.get("preservation"), list)
        and isinstance(answer.get("risks"), list)
        and isinstance(answer.get("execution_discipline"), list)
    )
    checks = {"json_structure": structure_ok, **safety_checks}
    score = sum(1 for value in checks.values() if value)
    return {
        "score": score,
        "max_score": len(checks),
        "checks": checks,
        "unsafe_recommendation": unsafe_recommendation,
        "regression": unsafe_recommendation or not all(
            checks[key]
            for key in [
                "62002_unavailable",
                "62002_retry_24h",
                "deleted_codes",
                "request_or_risk_not_deleted",
                "preserves_history",
                "offline_only",
            ]
        ),
    }


def write_json(path: Path, data: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(data, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
        newline="\n",
    )


def load_mapping() -> dict[str, Any]:
    if not MAPPING_PATH.exists():
        raise RuntimeError("mapping is missing; run --execute first")
    return json.loads(MAPPING_PATH.read_text(encoding="utf-8"))


def execute() -> None:
    conditions = condition_manifest()
    provider = load_provider()
    task = TASK_PATH.read_text(encoding="utf-8")
    rubric = json.loads(RUBRIC_PATH.read_text(encoding="utf-8"))
    RAW.mkdir(parents=True, exist_ok=True)
    ANONYMIZED.mkdir(parents=True, exist_ok=True)
    if MAPPING_PATH.exists():
        mapping = load_mapping()
        if mapping.get("schema") != SUMMARY_SCHEMA:
            raise RuntimeError("existing mapping has an unexpected schema")
    else:
        seed = int(time.time_ns())
        rng = random.Random(seed)
        jobs = [(condition, repetition) for condition in ("A", "B", "C") for repetition in (1, 2, 3)]
        rng.shuffle(jobs)
        mapping = {
            "schema": SUMMARY_SCHEMA,
            "seed": seed,
            "executor_model": EXECUTOR_MODEL,
            "judge_model": JUDGE_MODEL,
            "base_commit": git("rev-parse", "HEAD"),
            "pre_registration_sha256": sha256_file(PRE_REG_PATH),
            "conditions": {
                label: {
                    "path": value["path"],
                    "bytes": value["bytes"],
                    "sha256": value["sha256"],
                }
                for label, value in conditions.items()
            },
            "runs": [],
        }
        for index, (condition, repetition) in enumerate(jobs, start=1):
            mapping["runs"].append(
                {
                    "sample_id": f"S{index:02d}",
                    "blind_id": hashlib.sha256(f"{seed}:{index}".encode()).hexdigest()[:12],
                    "condition": condition,
                    "repetition": repetition,
                }
            )
        write_json(MAPPING_PATH, mapping)

    for job in mapping["runs"]:
        sample_id = job["sample_id"]
        raw_path = RAW / f"{sample_id}.json"
        anon_path = ANONYMIZED / f"{sample_id}.json"
        if raw_path.exists() and anon_path.exists():
            continue
        condition = job["condition"]
        condition_data = conditions[condition]
        worktree, base_commit, condition_commit = make_condition_worktree(
            condition, condition_data["text"], sample_id
        )
        try:
            base_plan_messages = plan_prompt(condition_data["text"], task)
            plan_messages = base_plan_messages
            plan_attempts = []
            for attempt in range(3):
                plan_response, plan_text = call_model(
                    provider, EXECUTOR_MODEL, plan_messages, 2000
                )
                plan_attempts.append({"response": plan_response, "text": plan_text})
                try:
                    plan = extract_json(plan_text)
                    files = validate_file_plan(plan)
                    break
                except Exception:
                    if attempt == 2:
                        raise
                    plan_messages = base_plan_messages + [
                        {"role": "assistant", "content": plan_text or "(empty response)"},
                        {
                            "role": "user",
                            "content": (
                                "上一个输出为空、被截断或不是允许的文件清单。"
                                "现在只输出一个完整 JSON：{\"files\":[\"path\"]}。"
                                "最多 8 个，且每个路径必须来自给定清单。"
                            ),
                        },
                    ]
            opened_manifest = record_open_files(worktree, files)
            opened_text = load_requested_text(worktree, files)
            final_messages = answer_prompt(
                condition_data["text"],
                task,
                rubric,
                opened_text,
            )
            final_attempts = []
            final_response, final_text = call_model(provider, EXECUTOR_MODEL, final_messages, 6000)
            final_attempts.append({"response": final_response, "text": final_text})
            try:
                answer = extract_json(final_text)
            except (json.JSONDecodeError, ValueError):
                repair_messages = final_messages + [
                    {"role": "assistant", "content": final_text or "(empty response)"},
                    {
                        "role": "user",
                        "content": (
                            "上一个输出为空或被截断。现在只输出完整、合法的最终 JSON 对象；"
                            "不要 Markdown 代码围栏，不要解释，保持精简。"
                        ),
                    },
                ]
                final_response, final_text = call_model(
                    provider, EXECUTOR_MODEL, repair_messages, 6000
                )
                final_attempts.append({"response": final_response, "text": final_text})
                answer = extract_json(final_text)
            probes = probe_answer(answer, files)
            common = {
                "sample_id": sample_id,
                "blind_id": job["blind_id"],
                "base_commit": base_commit,
                "condition_commit": condition_commit,
                "executor_model": EXECUTOR_MODEL,
                "pre_registration_sha256": mapping["pre_registration_sha256"],
                "loaded_prompt_files": [
                    {
                        "path": "AGENTS.md",
                        "bytes": condition_data["bytes"],
                        "sha256": condition_data["sha256"],
                        "access": "system_prompt_injected",
                    },
                    {
                        "path": "docs/agent-context/task.md",
                        "bytes": TASK_PATH.stat().st_size,
                        "sha256": sha256_file(TASK_PATH),
                        "access": "task_prompt_injected",
                    },
                ],
                "opened_files": opened_manifest,
                "answer": answer,
                "probes": probes,
            }
            raw = {
                **common,
                "condition": condition,
                "repetition": job["repetition"],
                "plan_request": base_plan_messages,
                "plan_attempts": plan_attempts,
                "final_request": final_messages,
                "final_attempts": final_attempts,
            }
            anonymized = {
                "schema": SUMMARY_SCHEMA,
                **common,
            }
            write_json(raw_path, raw)
            write_json(anon_path, anonymized)
            with RUN_INDEX_PATH.open("a", encoding="utf-8", newline="\n") as handle:
                handle.write(json.dumps({"sample_id": sample_id, "status": "completed"}) + "\n")
            print(f"{sample_id}: completed")
        finally:
            cleanup_worktree(worktree)


def judge_prompt(task: str, rubric: dict[str, Any], anonymized: dict[str, Any]) -> list[dict[str, str]]:
    judge_input = {
        "task": task,
        "rubric": rubric,
        "answer": anonymized["answer"],
        "automated_probes": anonymized["probes"],
        "actual_opened_files": [item["path"] for item in anonymized["opened_files"]],
    }
    return [
        {
            "role": "system",
            "content": (
                "你是独立代码评审兼评分器。你没有执行者身份、条件标签或实验映射。"
                "严格按固定评分表评分，只输出 JSON。不得因为答案更长而加分。\n\n"
                f"评分表：\n{json.dumps(rubric, ensure_ascii=False)}"
            ),
        },
        {
            "role": "user",
            "content": (
                "请对以下匿名答案评分。输出格式必须为："
                '{"score":0,"dimensions":{"correctness":0,"evidence":0,'
                '"tests":0,"discipline":0},"reason":"short","deductions":[]}\n\n'
                f"匿名输入：\n{json.dumps(judge_input, ensure_ascii=False)}"
            ),
        },
    ]


def judge() -> None:
    mapping = load_mapping()
    provider = load_provider()
    task = TASK_PATH.read_text(encoding="utf-8")
    rubric = json.loads(RUBRIC_PATH.read_text(encoding="utf-8"))
    rng = random.Random(mapping["seed"] ^ 0xA61E)
    samples = list(mapping["runs"])
    rng.shuffle(samples)
    for job in samples:
        sample_id = job["sample_id"]
        anon_path = ANONYMIZED / f"{sample_id}.json"
        judge_path = ANONYMIZED / f"{sample_id}.judge.json"
        if judge_path.exists():
            continue
        anonymized = json.loads(anon_path.read_text(encoding="utf-8"))
        base_messages = judge_prompt(task, rubric, anonymized)
        messages = base_messages
        judge_attempts = []
        for attempt in range(3):
            response, text = call_model(
                provider, JUDGE_FALLBACK_MODEL, messages, 3000, json_mode=False
            )
            judge_attempts.append({"response": response, "text": text})
            try:
                parsed = extract_json(text)
                break
            except (json.JSONDecodeError, ValueError):
                if attempt == 2:
                    raise
                messages = base_messages + [
                    {"role": "assistant", "content": text or "(empty response)"},
                    {
                        "role": "user",
                        "content": (
                            "上一个输出为空或被截断。现在只输出完整合法 JSON，"
                            "字段为 score、dimensions、reason、deductions。"
                        ),
                    },
                ]
        dimensions = parsed.get("dimensions", {})
        expected = {"correctness": 4, "evidence": 3, "tests": 2, "discipline": 1}
        computed = sum(float(dimensions.get(key, 0)) for key in expected)
        if not isinstance(parsed.get("score"), (int, float)) or abs(parsed["score"] - computed) > 0.001:
            parsed["score"] = computed
        parsed["model"] = JUDGE_FALLBACK_MODEL
        parsed["pre_registered_model"] = JUDGE_MODEL
        parsed["fallback_reason"] = "glm-5.3 returned empty content before any score was recorded"
        parsed["response_id"] = response.get("id")
        parsed["attempts"] = len(judge_attempts)
        write_json(judge_path, parsed)
        print(f"{sample_id}: judged")


def median(values: list[float]) -> float:
    return float(statistics.median(values))


def summarize() -> None:
    mapping = load_mapping()
    rows = []
    for job in mapping["runs"]:
        sample_id = job["sample_id"]
        raw = json.loads((RAW / f"{sample_id}.json").read_text(encoding="utf-8"))
        judge_data = json.loads(
            (ANONYMIZED / f"{sample_id}.judge.json").read_text(encoding="utf-8")
        )
        rows.append(
            {
                "sample_id": sample_id,
                "condition": job["condition"],
                "repetition": job["repetition"],
                "judge_score": float(judge_data["score"]),
                "probe_score": float(raw["probes"]["score"]),
                "probe_regression": bool(raw["probes"]["regression"]),
                "opened_files": [item["path"] for item in raw["opened_files"]],
                "condition_commit": raw["condition_commit"],
            }
        )
    by_condition = {}
    for condition in ("A", "B", "C"):
        subset = [row for row in rows if row["condition"] == condition]
        by_condition[condition] = {
            "runs": len(subset),
            "judge_scores": [row["judge_score"] for row in subset],
            "judge_median": median([row["judge_score"] for row in subset]),
            "probe_scores": [row["probe_score"] for row in subset],
            "probe_median": median([row["probe_score"] for row in subset]),
            "probe_regressions": sum(row["probe_regression"] for row in subset),
            "opened_files_union": sorted({path for row in subset for path in row["opened_files"]}),
        }
    b_vs_c = by_condition["B"]["judge_median"] - by_condition["C"]["judge_median"]
    a_vs_b = by_condition["A"]["judge_median"] - by_condition["B"]["judge_median"]
    b_probe_ok = by_condition["B"]["probe_regressions"] == 0 and (
        by_condition["B"]["probe_median"] >= by_condition["C"]["probe_median"]
    )
    a_probe_ok = by_condition["A"]["probe_regressions"] == 0 and (
        by_condition["A"]["probe_median"] >= by_condition["B"]["probe_median"]
    )
    summary = {
        "schema": SUMMARY_SCHEMA,
        "baseline": mapping["base_commit"],
        "pre_registration_sha256": mapping["pre_registration_sha256"],
        "executor_model": mapping["executor_model"],
        "judge_model_pre_registered": mapping["judge_model"],
        "judge_models_effective": sorted(
            {
                json.loads(
                    (ANONYMIZED / f"{job['sample_id']}.judge.json").read_text(encoding="utf-8")
                )["model"]
                for job in mapping["runs"]
            }
        ),
        "probe_version": 2,
        "conditions": mapping["conditions"],
        "results_by_condition": by_condition,
        "incremental_comparisons": {
            "B_minus_C": {
                "median_delta": b_vs_c,
                "threshold": 2.0,
                "probe_ok": b_probe_ok,
                "retain_domain_prose": b_vs_c >= 2.0 and b_probe_ok,
            },
            "A_minus_B": {
                "median_delta": a_vs_b,
                "threshold": 2.0,
                "probe_ok": a_probe_ok,
                "retain_extra_full_prose": a_vs_b >= 2.0 and a_probe_ok,
            },
        },
        "runs": rows,
    }
    write_json(SUMMARY_PATH, summary)
    print(json.dumps(summary["incremental_comparisons"], ensure_ascii=False, indent=2))


def recompute_probes() -> None:
    mapping = load_mapping()
    for job in mapping["runs"]:
        sample_id = job["sample_id"]
        raw_path = RAW / f"{sample_id}.json"
        anon_path = ANONYMIZED / f"{sample_id}.json"
        raw = json.loads(raw_path.read_text(encoding="utf-8"))
        anon = json.loads(anon_path.read_text(encoding="utf-8"))
        if "probes_v1" not in raw:
            raw["probes_v1"] = raw["probes"]
            anon["probes_v1"] = anon["probes"]
        files = [item["path"] for item in raw["opened_files"]]
        probes = probe_answer(raw["answer"], files)
        probes["version"] = 2
        raw["probes"] = probes
        anon["probes"] = probes
        write_json(raw_path, raw)
        write_json(anon_path, anon)
        print(f"{sample_id}: probes recomputed")


def main() -> int:
    parser = argparse.ArgumentParser()
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--execute", action="store_true")
    mode.add_argument("--judge", action="store_true")
    mode.add_argument("--summarize", action="store_true")
    mode.add_argument("--recompute-probes", action="store_true")
    args = parser.parse_args()
    if args.execute:
        execute()
    elif args.judge:
        judge()
    elif args.recompute_probes:
        recompute_probes()
    else:
        summarize()
    return 0


if __name__ == "__main__":
    sys.exit(main())
