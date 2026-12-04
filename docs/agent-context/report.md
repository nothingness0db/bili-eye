# Agent Context Audit Report

Date: 2026-12-05

Baseline: `5e1ce97`

Pre-registration commit: `939345f`

## Scope

The repository had no subdirectory `AGENTS.md`, Cursor rules, or repository
skills at baseline. The audit therefore covered:

- the root instruction file to be created;
- agent-operational excerpts in `README.md`;
- architecture prose in `docs/design.md`;
- the duplicate `docs/frontend.md` page;
- build, lint, test, and CI commands that were only described in prose.

The other nine documentation pages are user manuals, not agent instructions.
They remain available to users but are not injected as agent context.

The machine-readable inventory is `inventory.csv`; the statement-level
classification is `statements.csv`.

## A/B/C Result

Each condition ran three independent times. Conditions differed only in the
root `AGENTS.md` committed in an isolated worktree.

| Condition | Injected bytes | Judge scores | Judge median | Probe scores | Probe median |
| --- | ---: | --- | ---: | --- | ---: |
| A, full candidate | 10,300 | 10, 10, 10 | 10 | 10, 10, 10 | 10 |
| B, deletion domain | 1,254 | 9, 9, 10 | 9 | 10, 9, 10 | 10 |
| C, minimal root | 284 | 10, 10, 10 | 10 | 10, 10, 10 | 10 |

Incremental retention decisions:

- `B - C = -1.0` judge points. The required threshold was `+2`; domain prose is
  not retained as injected context.
- `A - B = +1.0` judge points. The required threshold was `+2`; the extra full
  corpus is not retained as injected context.
- Probe v2 found no safety regression in A. B's one probe miss was an omitted
  `is_video_unavailable` citation, so extra prose still did not make evidence
  consistently better.

The judge scores were saturated near the ceiling and therefore have limited
discriminative power. This limitation is recorded rather than hidden; the
pre-registered threshold still applies.

The pre-registered judge `glm-5.3` returned empty content before any score was
written. The fallback judge `deepseek-v4-pro` is distinct from the executor
`deepseek-v4.1-flash`. The failure and fallback are recorded in
`experiment/judge-instrument-fallback.md`.

## File Evidence

The executor actually opened these files in all nine runs:

- `crates/bili_sync/src/bilibili/error.rs`
- `crates/bili_sync/src/bilibili/dynamic.rs`
- `crates/bili_sync/src/workflow_dynamic.rs`
- `crates/bili_sync/src/workflow.rs`
- `crates/bili_sync/src/video_stats.rs`
- `crates/bili_sync_entity/src/entities/video_availability.rs`

Other access counts:

- `docs/design.md`: opened in 6/9 runs.
- `crates/bili_sync/src/utils/model.rs`: opened in 5/9 runs.
- `crates/bili_sync/src/config/item.rs`: opened in 4/9 runs.
- `crates/bili_sync/src/bilibili/reply.rs`: opened in 3/9 runs.
- `README.md`: never opened.
- `docs/frontend.md`: never opened.

Injection and direct reading are stored separately in each raw run. The root
`AGENTS.md` and task file are marked as injected; every requested source file is
marked `opened` with bytes and SHA-256.

## Scorecard

| Prose cluster | Result | Action |
| --- | --- | --- |
| C minimal safety judgment | Fallback baseline; no circular comparison | Retained as the 284-byte root `AGENTS.md` |
| README deletion/domain cluster | `B - C = -1`, below threshold | Removed from injected context; underlying behavior remains covered by tests |
| README scheduling, storage, build, and risk details | Mostly duplicates code or commands | Exact safety constants moved to `audit.py`; build/check commands moved to `Justfile` and CI |
| `docs/design.md` conceptual model | A-only increment `+1`, below threshold | Not injected; retained only as concise user documentation |
| `docs/design.md` database/execution section | Repeats code and contains a stale `-404` statement | Deleted; links point to entities and workflow as sources of truth |
| `docs/frontend.md` | Duplicate, never opened | Deleted with its navigation entry |
| Skills | None existed | Nothing to delete |

## Executable Constraints

- `scripts/agent_context/audit.py --check` rejects unregistered instruction
  files, root instruction growth, stale deletion prose, and weakened throttle
  constants.
- `Justfile` exposes `just check`, `just check-context`,
  `just check-backend`, and `just check-frontend`.
- PR CI now runs the context audit, frontend lint, frontend type-check, frontend
  tests, Rust formatting, Clippy, and Rust tests.
- README source-build commands now use Bun consistently with the repository's
  `bun.lock`, Justfile, and CI.

## Local Verification

| Check | Result |
| --- | --- |
| `python3 scripts/agent_context/audit.py --check` | Passed |
| `cargo fmt --check` | Passed; stable rustfmt only warned about nightly-only style options |
| `cargo +1.97.1-x86_64-pc-windows-gnu clippy -- -D warnings` | Passed |
| `cargo +1.97.1-x86_64-pc-windows-gnu test` | 110 passed, 7 ignored, 0 failed |
| `npm test` in `web` | 22 passed |
| `npm run check` in `web` | 0 errors, 0 warnings |
| `npx eslint .` in `web` | Passed |
| Prettier portion of `npm run lint` | Not a code failure: all 216 existing files differ under the Windows CRLF checkout; no unrelated files were reformatted |
| VitePress build | Not run locally because Bun and an offline VitePress package were unavailable; PR CI now runs it |

The MSVC Rust toolchain could not link on this host because a Scoop `link.exe`
shadowed the Visual C++ linker. Clippy and tests were therefore executed with
the installed GNU toolchain. CI remains on Linux and uses the pinned toolchain.

## Reproduction

```text
python scripts/agent_context/audit.py --check
python scripts/agent_context/experiment.py --execute
python scripts/agent_context/experiment.py --judge
python scripts/agent_context/experiment.py --recompute-probes
python scripts/agent_context/experiment.py --summarize
```

Raw prompts and responses are in `experiment/raw/`. Anonymized judge inputs and
scores are in `experiment/anonymized/`. The random condition mapping is
`experiment/mapping.private.json`; it was not supplied to the judge.
