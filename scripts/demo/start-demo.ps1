param(
    [switch]$Restart,
    [int]$ApiPort = 12345,
    [int]$WebPort = 5173
)

$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$Runtime = Join-Path $Root ".demo-runtime"
$ConfigDir = Join-Path $Runtime "config"
$Database = Join-Path $ConfigDir "data.sqlite"
$StatePath = Join-Path $Runtime "state.json"
$BackendExe = Join-Path $Root "target\debug\bili-eye.exe"
$SeedScript = Join-Path $PSScriptRoot "seed_video_demo.py"
$ConfigureScript = Join-Path $PSScriptRoot "configure_demo.py"
$ViteEntry = Join-Path $Root "web\node_modules\vite\bin\vite.js"

function Test-PortFree {
    param([int]$Port)
    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, $Port)
    try {
        $listener.Start()
        return $true
    }
    catch {
        return $false
    }
    finally {
        $listener.Stop()
    }
}

function Find-FreePort {
    param([int]$Start)
    $port = $Start
    while (-not (Test-PortFree $port)) {
        $port += 1
    }
    return $port
}

function Stop-DemoProcesses {
    if (-not (Test-Path $StatePath)) {
        return
    }

    $state = Get-Content -Raw $StatePath | ConvertFrom-Json
    foreach ($processId in @($state.backendPid, $state.webPid)) {
        if ($processId) {
            Stop-Process -Id $processId -Force -ErrorAction SilentlyContinue
        }
    }
}

if ($Restart) {
    Stop-DemoProcesses
}

if (-not (Test-Path $BackendExe)) {
    throw "Missing $BackendExe. Build it with: cargo +stable-x86_64-pc-windows-gnu build"
}

if (-not (Test-Path $ViteEntry)) {
    throw "Missing web dependencies. Run: cd web; npm install"
}

New-Item -ItemType Directory -Force $ConfigDir | Out-Null
$ApiPort = Find-FreePort $ApiPort
$WebPort = Find-FreePort $WebPort

$databaseConfigured = $false
if (Test-Path $Database) {
    try {
        $configRows = (& sqlite3 $Database "SELECT COUNT(*) FROM config;" 2>$null)
        $databaseConfigured = ($configRows -eq "1")
    }
    catch {
        $databaseConfigured = $false
    }
}

if (-not $databaseConfigured) {
    $bootstrapLog = Join-Path $Runtime "backend-bootstrap.out.log"
    $bootstrapError = Join-Path $Runtime "backend-bootstrap.err.log"
    $bootstrap = Start-Process `
        -FilePath $BackendExe `
        -ArgumentList @("--config-dir", $ConfigDir) `
        -WorkingDirectory $Root `
        -WindowStyle Hidden `
        -RedirectStandardOutput $bootstrapLog `
        -RedirectStandardError $bootstrapError `
        -PassThru

    $deadline = (Get-Date).AddSeconds(30)
    while ((Get-Date) -lt $deadline) {
        if (Test-Path $Database) {
            try {
                $configRows = (& sqlite3 $Database "SELECT COUNT(*) FROM config;" 2>$null)
                if ($configRows -eq "1") {
                    $databaseConfigured = $true
                    break
                }
            }
            catch {
                # Migration may still be creating tables.
            }
        }
        Start-Sleep -Milliseconds 250
    }
    Stop-Process -Id $bootstrap.Id -Force -ErrorAction SilentlyContinue
    if (-not $databaseConfigured) {
        throw "The database migration did not complete. Check $bootstrapError"
    }
}

$config = (& python $ConfigureScript --db $Database --api-port $ApiPort) | ConvertFrom-Json
if (-not $config.auth_token) {
    throw "The isolated database could not be configured."
}

& python $SeedScript --db $Database
if ($LASTEXITCODE -ne 0) {
    throw "Demo seeding failed."
}

& sqlite3 $Database @"
UPDATE submission SET enabled = 0 WHERE path LIKE '__bili_eye_demo__/%';
UPDATE favorite SET enabled = 0 WHERE path LIKE '__bili_eye_demo__/%';
UPDATE collection SET enabled = 0 WHERE path LIKE '__bili_eye_demo__/%';
UPDATE watch_later SET enabled = 0 WHERE path LIKE '__bili_eye_demo__/%';
"@

$env:HTTP_PROXY = "http://127.0.0.1:9"
$env:HTTPS_PROXY = "http://127.0.0.1:9"
$env:ALL_PROXY = "http://127.0.0.1:9"
$env:NO_PROXY = "127.0.0.1,localhost"
$env:BILI_EYE_OPERATOR_DEMO = "1"

$backendLog = Join-Path $Runtime "backend.out.log"
$backendError = Join-Path $Runtime "backend.err.log"
$backend = Start-Process `
    -FilePath $BackendExe `
    -ArgumentList @("--config-dir", $ConfigDir) `
    -WorkingDirectory $Root `
    -WindowStyle Hidden `
    -RedirectStandardOutput $backendLog `
    -RedirectStandardError $backendError `
    -PassThru

$headers = @{ Authorization = $config.auth_token }
$deadline = (Get-Date).AddSeconds(30)
$apiReady = $false
while ((Get-Date) -lt $deadline) {
    try {
        $response = Invoke-RestMethod -Uri "http://127.0.0.1:$ApiPort/api/video-sources" -Headers $headers -TimeoutSec 2
        if ($response.status_code -eq 200) {
            $apiReady = $true
            break
        }
    }
    catch {
        Start-Sleep -Milliseconds 350
    }
}
if (-not $apiReady) {
    Stop-Process -Id $backend.Id -Force -ErrorAction SilentlyContinue
    throw "The isolated API did not become ready. Check $backendError"
}

$env:BILI_SYNC_API_TARGET = "http://127.0.0.1:$ApiPort"
$env:BILI_SYNC_AUTH_TOKEN = $config.auth_token
$viteLog = Join-Path $Runtime "vite.out.log"
$viteError = Join-Path $Runtime "vite.err.log"
$node = (Get-Command node).Source
$web = Start-Process `
    -FilePath $node `
        -ArgumentList @($ViteEntry, "--host", "0.0.0.0", "--port", "$WebPort", "--force") `
    -WorkingDirectory (Join-Path $Root "web") `
    -WindowStyle Hidden `
    -RedirectStandardOutput $viteLog `
    -RedirectStandardError $viteError `
    -PassThru

$deadline = (Get-Date).AddSeconds(30)
$webReady = $false
while ((Get-Date) -lt $deadline) {
    try {
        $response = Invoke-WebRequest -UseBasicParsing -Uri "http://127.0.0.1:$WebPort/videos" -TimeoutSec 2
        if ($response.StatusCode -eq 200) {
            $webReady = $true
            break
        }
    }
    catch {
        Start-Sleep -Milliseconds 350
    }
}
if (-not $webReady) {
    Stop-Process -Id $web.Id, $backend.Id -Force -ErrorAction SilentlyContinue
    throw "Vite did not become ready. Check $viteError"
}

$tailscaleIp = $null
if (Get-Command tailscale -ErrorAction SilentlyContinue) {
    $tailscaleIp = (& tailscale ip -4 2>$null | Select-Object -First 1)
}

$state = [ordered]@{
    backendPid = $backend.Id
    webPid = $web.Id
    apiPort = $ApiPort
    webPort = $WebPort
    localUrl = "http://127.0.0.1:$WebPort/videos"
    tailscaleUrl = if ($tailscaleIp) { "http://${tailscaleIp}:$WebPort/videos" } else { $null }
    dataDirectory = $ConfigDir
    database = $Database
}
$state | ConvertTo-Json -Depth 5 | Set-Content -Encoding UTF8 $StatePath
$state | ConvertTo-Json -Depth 5
