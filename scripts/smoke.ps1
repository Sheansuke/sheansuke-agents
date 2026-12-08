[CmdletBinding()]
param([switch] $Live)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$url = 'http://127.0.0.1:4380'
# The local web server needs its run's token: start it with SHEANSUKE_WEB_TOKEN set (16+ letters, digits, - or _) and the same variable here.
$headers = @{'X-Sheansuke-UI'=$env:SHEANSUKE_WEB_TOKEN}
$exe = Join-Path $root 'target\debug\sheansuke-agents.exe'

function Start-Engine {
    $p = Start-Process -FilePath $exe -WorkingDirectory $root -WindowStyle Hidden -PassThru
    for ($i=0; $i -lt 45; $i++) {
        $p.Refresh()
        if ($p.HasExited) { throw "El motor se cerró con código $($p.ExitCode)." }
        try { $null = Invoke-RestMethod "$url/api/runs" -TimeoutSec 2; return $p }
        catch { Start-Sleep -Milliseconds 300 }
    }
    Stop-Process -Id $p.Id
    throw 'El motor no respondió.'
}
function Stop-Engine($p) { if ($p -and !$p.HasExited) { Stop-Process -Id $p.Id; $p.WaitForExit() } }
function Get-Run($id) { $data = (Invoke-WebRequest "$url/api/runs" -UseBasicParsing -TimeoutSec 5).Content | ConvertFrom-Json; foreach ($item in $data) { if ($item.id -eq $id) { return $item } } }
function Wait-ForProposal($id, $limit) {
    $until = (Get-Date).AddSeconds($limit)
    do {
        $r = Get-Run $id
        if ($r.phase -eq 'approval') { return $r }
        if ($r.phase -in @('failed','interrupted')) { throw "$($r.phase): $($r.detail)" }
        Start-Sleep -Milliseconds 500
    } while ((Get-Date) -lt $until)
    throw 'La prueba se quedó esperando la propuesta.'
}
function Post($path, $body) {
    Invoke-RestMethod "$url$path" -Method Post -Headers $headers -ContentType 'application/json' -Body $body -TimeoutSec 10
}
try {
    $null = Invoke-RestMethod "$url/api/runs" -TimeoutSec 2
    throw 'Detén el servidor actual antes de iniciar la prueba.'
} catch {
    if ($_.Exception.Message -eq 'Detén el servidor actual antes de iniciar la prueba.') { throw }
}

$p = $null
try {
    $p = Start-Engine
    $page = Invoke-WebRequest "$url/" -UseBasicParsing -TimeoutSec 10
    if ($page.StatusCode -ne 200 -or !$page.Content.Contains('Sheansuke Agents')) { throw 'No se pudo cargar la página.' }
    $mode = if ($Live) { 'live' } else { 'simulated' }
    $run = Post '/api/runs' ('{"mode":"' + $mode + '"}')
    Write-Output "Iniciada: $($run.id) ($mode)"
    $ready = Wait-ForProposal $run.id $(if ($Live) {190} else {12})
    if (!$ready.analysis -or !$ready.proposal) { throw 'Hay un entregable vacío.' }
    $folder = Join-Path $root ('.sheansuke\runs\' + $run.id)
    $file = Join-Path $folder 'artifacts\plan.md'
    if (Test-Path -LiteralPath $file) { throw 'No debe existir un plan antes de la aprobación.' }
    if ($Live -and !(Test-Path -LiteralPath (Join-Path $folder 'worker\mcp-called'))) { throw 'Falta evidencia del MCP.' }
    Stop-Engine $p
    $p = Start-Engine
    $reopened = Get-Run $run.id
    if ($reopened.phase -ne 'approval' -or $ready.proposal -ne $reopened.proposal) { throw 'No se recuperó la propuesta después de reiniciar.' }
    try {
        $null = Invoke-RestMethod "$url/api/runs/$($run.id)/approve" -Method Post -ContentType application/json -Body '{}' -TimeoutSec 5
        throw 'La confirmación sin la cabecera local debió rechazarse.'
    } catch {
        if ($_.Exception.Response.StatusCode.value__ -ne 403) { throw }
    }
    $saved = Post "/api/runs/$($run.id)/approve" '{}'
    if ($saved.phase -ne 'saved' -or (Get-Content -Raw -LiteralPath $file -Encoding utf8) -cne $ready.proposal) { throw 'No se guardó el contenido aprobado.' }
    $again = Post "/api/runs/$($run.id)/approve" '{}'
    if ($again.revision -ne $saved.revision) { throw 'La segunda aprobación no fue idempotente.' }
    Write-Output "OK ($mode): brief, propuesta, reinicio, aprobación y plan guardado."
} finally { Stop-Engine $p }

