param(
  [Parameter(Mandatory = $true)]
  [string]$ProfileRoot,
  [ValidateRange(0, 3600)]
  [int]$IdleSeconds = 300,
  [ValidateRange(1, 100)]
  [int]$Turns = 5
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$repo = (Resolve-Path (Join-Path $PSScriptRoot "../..")).Path
$exe = Join-Path $repo "target/performance-target/release/sheansuke-agents-desktop.exe"
$dbPath = Join-Path $ProfileRoot ".sheansukeagents/sheansukeagens.db"
if (!(Test-Path $exe)) { throw "Release executable not found: $exe" }
if (!(Test-Path $dbPath)) { throw "Initialize the isolated app profile once before running this measurement: $dbPath" }

# This synthetic fixture is written only into the supplied isolated profile.
$seed = @'
import { DatabaseSync } from "node:sqlite";
const db = new DatabaseSync(process.argv.at(-1));
db.prepare("insert or ignore into agents (id, department_id, name, provider, flow_position) values (?, ?, ?, ?, 1)")
  .run("performance-agent", "default", "PerfAgent", "codex");
db.close();
'@
& node --input-type=module -e $seed $dbPath
if ($LASTEXITCODE -ne 0) { throw "Could not seed the synthetic agent fixture ($LASTEXITCODE)" }

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes

$env:USERPROFILE = $ProfileRoot
$env:HOME = $ProfileRoot
$env:CODEX_HOME = Join-Path $ProfileRoot "codex-home"
$env:SHEANSUKE_NO_BROWSER = "1"
foreach ($name in @(
  "OPENAI_API_KEY", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN",
  "GEMINI_API_KEY", "GOOGLE_API_KEY", "GROQ_API_KEY", "MISTRAL_API_KEY", "OPENROUTER_API_KEY"
)) { Set-Item -Path "Env:$name" -Value "" }

$baselineWebViewIds = @{}
Get-Process msedgewebview2 -ErrorAction SilentlyContinue | ForEach-Object { $baselineWebViewIds[[string]$_.Id] = $true }
$sampleRows = [System.Collections.Generic.List[object]]::new()
$latencies = [System.Collections.Generic.List[object]]::new()
$exeStart = [System.Diagnostics.Stopwatch]::StartNew()
$stderr = Join-Path $ProfileRoot "performance-stderr.log"
$process = Start-Process -FilePath $exe -PassThru -RedirectStandardError $stderr

function Get-WindowElements {
  $process.Refresh()
  if (!$process.MainWindowHandle) { return @() }
  $window = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$process.MainWindowHandle)
  return $window.FindAll(
    [System.Windows.Automation.TreeScope]::Descendants,
    [System.Windows.Automation.Condition]::TrueCondition
  )
}

function Get-ProcessSample([string]$phase, [double]$elapsed) {
  $process.Refresh()
  if ($process.HasExited) { throw "The Tauri process exited during phase '$phase' with code $($process.ExitCode)" }
  $root = Get-Process -Id $process.Id -ErrorAction SilentlyContinue
  $web = @(Get-Process msedgewebview2 -ErrorAction SilentlyContinue | Where-Object {
    !$baselineWebViewIds.ContainsKey([string]$_.Id)
  })
  $sampleRows.Add([pscustomobject]@{
    phase = $phase
    elapsedSeconds = [math]::Round($elapsed, 2)
    rustCpuSeconds = if ($root) { [math]::Round($root.CPU, 3) } else { $null }
    rustWorkingSetMB = if ($root) { [math]::Round($root.WorkingSet64 / 1MB, 1) } else { $null }
    rustPrivateMB = if ($root) { [math]::Round($root.PrivateMemorySize64 / 1MB, 1) } else { $null }
    webviewProcessCount = $web.Count
    webviewCpuSeconds = [math]::Round((($web | Measure-Object CPU -Sum).Sum), 3)
    webviewWorkingSetMB = [math]::Round((($web | Measure-Object WorkingSet64 -Sum).Sum) / 1MB, 1)
    webviewPrivateMB = [math]::Round((($web | Measure-Object PrivateMemorySize64 -Sum).Sum) / 1MB, 1)
  })
}

try {
  $windowDeadline = [datetime]::UtcNow.AddSeconds(30)
  do {
    $process.Refresh()
    if ($process.HasExited) { throw "Tauri exited during startup with code $($process.ExitCode). See $stderr" }
    Start-Sleep -Milliseconds 50
  } while (!$process.MainWindowHandle -and [datetime]::UtcNow -lt $windowDeadline)
  if (!$process.MainWindowHandle) { throw "Timed out waiting for the Tauri window. See $stderr" }
  $windowMs = $exeStart.Elapsed.TotalMilliseconds

  $readyDeadline = [datetime]::UtcNow.AddSeconds(30)
  $elements = @()
  do {
    $elements = @(Get-WindowElements)
    if (@($elements | Where-Object { $_.Current.Name -match "^(Simulated|Simulado)$" }).Count -gt 0) { break }
    Start-Sleep -Milliseconds 100
  } while ([datetime]::UtcNow -lt $readyDeadline)
  if (@($elements | Where-Object { $_.Current.Name -match "^(Simulated|Simulado)$" }).Count -eq 0) {
    throw "The embedded test-mode UI did not become ready; expected the simulated-mode label. See $stderr"
  }
  $readyMs = $exeStart.Elapsed.TotalMilliseconds
  Get-ProcessSample "startup" $exeStart.Elapsed.TotalSeconds

  for ($turn = 1; $turn -le $Turns; $turn++) {
    $elements = @(Get-WindowElements)
    $composer = $elements | Where-Object { $_.Current.ControlType.ProgrammaticName -eq "ControlType.Edit" -and $_.Current.Name -match "Message to an agent|Mensaje para un agente" } | Select-Object -First 1
    $send = $elements | Where-Object { $_.Current.ControlType.ProgrammaticName -eq "ControlType.Button" -and $_.Current.Name -match "^(Send|Enviar)$" } | Select-Object -First 1
    if (!$composer -or !$send) { throw "Could not find the chat composer and send button on turn $turn" }

    $before = @($elements | Where-Object { $_.Current.Name -match "no agent was called|no se llamó a ningún agente" }).Count
    $composer.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue("@perfagent simulated performance turn $turn")

    # React replaces or updates the button node after the input event. Reacquire
    # the element after the composer becomes non-empty instead of invoking a stale UIA reference.
    $sendReady = $false
    $sendReadyDeadline = [datetime]::UtcNow.AddSeconds(5)
    do {
      $elements = @(Get-WindowElements)
      $send = $elements | Where-Object { $_.Current.ControlType.ProgrammaticName -eq "ControlType.Button" -and $_.Current.Name -match "^(Send|Enviar)$" } | Select-Object -First 1
      if ($send -and $send.Current.IsEnabled) { $sendReady = $true; break }
      Start-Sleep -Milliseconds 10
    } while ([datetime]::UtcNow -lt $sendReadyDeadline)
    if (!$sendReady) { throw "The send button did not become enabled on turn $turn" }

    $timer = [System.Diagnostics.Stopwatch]::StartNew()
    $send.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    $responseDeadline = [datetime]::UtcNow.AddSeconds(10)
    $after = $before
    do {
      Start-Sleep -Milliseconds 10
      $elements = @(Get-WindowElements)
      $after = @($elements | Where-Object { $_.Current.Name -match "no agent was called|no se llamó a ningún agente" }).Count
    } while ($after -le $before -and [datetime]::UtcNow -lt $responseDeadline)
    $timer.Stop()
    if ($after -le $before) { throw "No simulated assistant response appeared on turn $turn" }
    $latencies.Add([pscustomobject]@{ turn = $turn; responseMs = [math]::Round($timer.Elapsed.TotalMilliseconds, 2) })

    # The response text becomes accessible just before React clears the pending state.
    # The empty composer correctly leaves Send disabled; wait for the input to become writable.
    $readyDeadline = [datetime]::UtcNow.AddSeconds(5)
    $composerReady = $false
    do {
      $elements = @(Get-WindowElements)
      $composer = $elements | Where-Object { $_.Current.ControlType.ProgrammaticName -eq "ControlType.Edit" -and $_.Current.Name -match "Message to an agent|Mensaje para un agente" } | Select-Object -First 1
      if ($composer) {
        $composerReady = !$composer.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.IsReadOnly
        if ($composerReady) { break }
      }
      Start-Sleep -Milliseconds 10
    } while ([datetime]::UtcNow -lt $readyDeadline)
    if (!$composerReady) { throw "The composer did not return to writable state after turn $turn" }
    Get-ProcessSample "turn-$turn" $exeStart.Elapsed.TotalSeconds
  }

  $soak = [System.Diagnostics.Stopwatch]::StartNew()
  Get-ProcessSample "soak-start" $exeStart.Elapsed.TotalSeconds
  while ($soak.Elapsed.TotalSeconds -lt $IdleSeconds) {
    Start-Sleep -Seconds ([math]::Min(15, [math]::Max(1, $IdleSeconds - [int]$soak.Elapsed.TotalSeconds)))
    Get-ProcessSample "soak" $exeStart.Elapsed.TotalSeconds
  }
  $soak.Stop()
  Get-ProcessSample "soak-end" $exeStart.Elapsed.TotalSeconds

  $stamp = Get-Date -Format "yyyyMMdd-HHmmss"
  $sampleFile = Join-Path $ProfileRoot "samples-$stamp.csv"
  $latencyFile = Join-Path $ProfileRoot "latencies-$stamp.csv"
  $sampleRows | Export-Csv -NoTypeInformation -LiteralPath $sampleFile
  $latencies | Export-Csv -NoTypeInformation -LiteralPath $latencyFile
  [pscustomobject]@{
    executable = $exe
    sha256 = (Get-FileHash $exe -Algorithm SHA256).Hash
    startupWindowMs = [math]::Round($windowMs, 1)
    startupUiReadyMs = [math]::Round($readyMs, 1)
    simulatedTurns = $latencies.Count
    responseMs = @($latencies | ForEach-Object responseMs)
    samplesCsv = $sampleFile
    latenciesCsv = $latencyFile
  } | ConvertTo-Json -Depth 4
} finally {
  if ($process -and !$process.HasExited) {
    $process.CloseMainWindow() | Out-Null
    if (!$process.WaitForExit(5000)) { Stop-Process -Id $process.Id -Force }
  }
}
