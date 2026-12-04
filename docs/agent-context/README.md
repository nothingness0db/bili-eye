# Agent Context Audit

This directory contains the pre-registration, fixed task, conditions, raw
experiment records, anonymized judge inputs, and final scorecard for task #121.

Run the experiment only from a clean commit:

```text
python scripts/agent_context/experiment.py --execute
python scripts/agent_context/experiment.py --judge
python scripts/agent_context/experiment.py --recompute-probes
python scripts/agent_context/experiment.py --summarize
python scripts/agent_context/audit.py --check
```

The executor and judge use the configured OpenCode Go endpoint. Credentials are
read from `~/.eta/config.json` and are never written to experiment records.
