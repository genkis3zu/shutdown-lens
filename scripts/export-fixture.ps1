# テスト用のイベントログを XML で書き出す。ユーザー名・コンピューター名・SID は伏せる。
#
#   .\scripts\export-fixture.ps1 -From '2026-12-14T22:49:00' -To '2026-12-15T13:36:00' -Out tests\fixtures\2026-12-15-stuck.xml
#
# -From / -To はローカル時刻。ShutdownLens が読むのと同じイベント ID を System と Application から集める。
# wevtutil の標準出力はコンソールのコードページで化けるので、Get-WinEvent の ToXml() を使う。
param(
    [Parameter(Mandatory)] [datetime] $From,
    [Parameter(Mandatory)] [datetime] $To,
    [Parameter(Mandatory)] [string] $Out
)

$ErrorActionPreference = 'Stop'

$fromUtc = $From.ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss.fff'Z'")
$toUtc = $To.ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss.fff'Z'")
$range = "TimeCreated[@SystemTime>='$fromUtc' and @SystemTime<='$toUtc']"

$systemIds = 41, 1074, 6005, 6006, 6008, 100, 7043, 7011, 7009, 10010, 26
$systemFilter = ($systemIds | ForEach-Object { "EventID=$_" }) -join ' or '
$queries = @(
    @{ Log = 'System'; XPath = "*[System[($systemFilter) and $range]]" },
    @{ Log = 'Application'; XPath = "*[System[(EventID=1002) and $range]]" }
)

$events = foreach ($q in $queries) {
    Get-WinEvent -LogName $q.Log -FilterXPath $q.XPath -ErrorAction SilentlyContinue
}
$events = $events | Sort-Object TimeCreated, RecordId

$user = $env:USERNAME
$computer = $env:COMPUTERNAME
$sid = ([System.Security.Principal.WindowsIdentity]::GetCurrent()).User.AccountDomainSid.Value

$lines = foreach ($e in $events) {
    $xml = $e.ToXml()
    $xml = $xml -replace [regex]::Escape($sid), 'S-1-5-21-1000000000-1000000000-1000000000'
    $xml = $xml -ireplace [regex]::Escape($computer), 'TEST-PC'
    $xml = $xml -ireplace "\b$([regex]::Escape($user))\b", 'testuser'
    $xml
}

$body = "<Events>`n" + ($lines -join "`n") + "`n</Events>`n"
$leak = @($user, $computer) | Where-Object { $body -imatch [regex]::Escape($_) }
if ($leak) { throw "伏せ字の漏れ: $($leak -join ', ')" }

$outPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
New-Item -ItemType Directory -Force (Split-Path -Parent $outPath) | Out-Null
[System.IO.File]::WriteAllText($outPath, $body, (New-Object System.Text.UTF8Encoding $false))
Write-Host "$($events.Count) 件 → $Out"
