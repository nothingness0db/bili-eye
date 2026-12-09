# Local video demo

All demo data is synthetic and lives under `.demo-runtime/`. The launcher binds the API
to loopback, sends outbound HTTP through a closed local proxy, disables demo source
scheduling, and serves only Vite on the LAN/Tailscale interface.

## Start

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/demo/start-demo.ps1 -Restart
```

The command seeds or refreshes 7 submission sources (one hidden), 3 favorites, 2
collections, watch later, 24 videos, dynamic sources, dynamics, comments, UP/video/electric
statistics, one Operator task preview, two candidates, an approval, and result artifacts.
The model-service fixture includes a normal Eta Token Plan, normal DeepSeek and OpenCode
Zen sources, plus an auth-expired OpenRouter source. Eta account status includes a healthy
Codex connection and an expired Grok connection. API keys remain server-side and are shown
only as masked suffixes; the Eta source never stores CPA credentials.
It reuses 12345/5173 when free and chooses the next free ports when occupied. The
`BILI_EYE_OPERATOR_DEMO=1` sidecar fixture makes writes simulated and never contacts
Bilibili.

## Seed or clean

```powershell
python scripts/demo/seed_video_demo.py --db .demo-runtime/config/data.sqlite
python scripts/demo/seed_video_demo.py --db .demo-runtime/config/data.sqlite --clean
```

The seed is repeatable. `--clean` removes only rows marked with the demo path prefix
and demo BVID prefix.
