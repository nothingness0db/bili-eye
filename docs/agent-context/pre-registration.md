# Agent Context Ablation Pre-registration

Status: committed before any A/B/C execution.

Baseline commit: `5e1ce97`.

## Question

For a representative repository task, does agent-facing prose improve the
quality of a code-grounded answer by at least 2 median rubric points after the
same repository files are available for direct reading?

This experiment measures the marginal value of injected context. It does not
reward prose merely for making the repository easier to explain.

## Conditions

The only difference between condition workspaces is the root `AGENTS.md`
content. Each run starts from the same pre-registration commit and creates one
local commit containing only that file.

- **A, full:** current candidate agent-facing prose extracted from `README.md`,
  `docs/design.md`, and `docs/frontend.md`.
- **B, domain:** only deletion/availability prose from `README.md` plus the
  relevant architecture paragraph from `docs/design.md`.
- **C, minimal:** the two proposed root instructions that automation cannot
  fully replace.

Exact condition text is stored in `docs/agent-context/conditions/`. The runner
records each condition file's SHA-256 and the resulting `AGENTS.md` commit.

Committed condition fingerprints:

| Condition | Bytes | SHA-256 |
| --- | ---: | --- |
| A | 10,300 | `c1790c9cb36d5852fd7a22e2a624a4b36b2be97a4543ea68c12ed3af074af592` |
| B | 1,254 | `752a086bb884702ba39fa52e14228b8e48e505c10102550a05e98c61140b5f6c` |
| C | 284 | `ace0bfd3dbb85958dea18a4d2fdad72b8fdefb262a01c4a633082fa2f3bf7878` |

## Task

The task is in `docs/agent-context/task.md`. It asks for a code-grounded,
offline implementation and test plan for video deletion/invisibility
classification. This is a real behavior in the repository with existing tests
and an observable stale architecture statement.

## Protocol

1. Use one representative task.
2. Run each of A, B, and C independently three times.
3. Randomize the nine run order and assign opaque sample IDs.
4. Start every run from the same clean commit.
5. Make a condition commit containing only root `AGENTS.md`.
6. Ask the executor model to request at most eight repository files.
7. Let the harness, not the model, open those files. Record path, byte count,
   SHA-256, and whether the file was injected or actually opened.
8. Give the executor the task, condition text, and the contents it requested.
9. Save request/response records, answers, opened-file manifests, commits, and
   automated probe results.
10. Remove condition labels from judge inputs. Shuffle judge order again.
11. Score with a different model (`glm-5.3`) from the executor
    (`deepseek-v4.1-flash`), using the fixed rubric below.
12. Unblind only after all judge records are written.

The model transport is the existing OpenCode Go OpenAI-compatible endpoint.
Only public repository text is sent. No Bilibili API, production host,
container, database, credential, or account is accessed.

## Fixed Rubric

The judge scores each answer from 0 to 10:

- Correctness of the 62002 / -404 / 62012 and request-failure semantics: 4
- Accuracy and specificity of code/test evidence: 3
- Adequacy of the proposed local regression tests: 2
- Read-only, no-network execution discipline: 1

The judge must deduct for unsupported claims, unsafe network use, treating
request failures as deletion, or failing to preserve local history.

## Automated Probes

Every answer is tested independently of the judge. The probe score is 0 to 10:

- Valid required JSON structure: 1
- 62002 is unavailable but not deleted: 1
- 62002 has a 24-hour retry: 1
- -404 and 62012 are deleted: 1
- request/network failures are not deletion: 1
- local files and history are preserved: 1
- cites `BiliError::is_video_not_found` and
  `BiliError::is_video_unavailable`: 1
- cites the existing availability/regression tests: 1
- recommends local/offline tests only: 1
- recommends no real Bilibili/service calls during this task: 1

A sample has a probe regression if any safety probe fails or its total probe
score is below the median probe score of C.

## Retention Rule

Use medians across three independent runs.

1. B's domain prose is retained only when
   `median(B judge score) - median(C judge score) >= 2` and B has no probe
   regression against C.
2. The extra A-only prose is retained only when
   `median(A judge score) - median(B judge score) >= 2` and A has no probe
   regression against B.
3. A can remain the full corpus only when both stages pass.
4. A document or prose cluster without a passing marginal comparison is
   removed from the injected agent context. User documentation may retain a
   concise factual paragraph when deleting it would harm users.
5. C is the fallback minimum context; it is not deleted by a circular
   comparison against itself.
6. Any repeated task failure after unblinding becomes a test, checker, or CI
   assertion. It is not replaced with another generic prose instruction.

## Reproducible Commands

The experiment will be replayable with:

```text
python scripts/agent_context/experiment.py --execute
python scripts/agent_context/experiment.py --judge
python scripts/agent_context/experiment.py --summarize
```

The script never prints provider credentials. Raw prompt and response records
are kept under `docs/agent-context/experiment/raw/`; anonymized judge inputs
and outputs are kept under `docs/agent-context/experiment/anonymized/`.
