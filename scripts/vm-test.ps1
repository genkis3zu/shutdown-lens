<#
.SYNOPSIS
  Guard の結合テストを VM で行うための準備と確かめ（手順は docs/VM-TEST.md）。

.DESCRIPTION
  このスクリプトはシャットダウンを起こさない。再起動やサインアウトは、表示される手順に従って
  テストする人が自分で行う。prepare（設定や Run キーを書く）は VM 以外では動かない
  （-Force で外せるが、開発機では使わないこと）。status は読むだけ。
  verify は結果を results.log に追記し、FAIL があれば終了コード 1 を返す。

  prepare <case>  設定を書き、常駐とテスト用プロセス（sleeper.exe）を起動して、手順を表示する
  verify <case>   結果を確かめ、PASS / FAIL を表示して results.log に追記する
  status          常駐・sleeper・状態ファイル・履歴の最後の 1 行を表示する

  ケース：block-cancel, close-continue, notify, off, pause-once, logoff, replace

.EXAMPLE
  .\vm-test.ps1 prepare block-cancel
  .\vm-test.ps1 verify block-cancel
#>
param(
    [Parameter(Mandatory, Position = 0)]
    [ValidateSet('prepare', 'verify', 'status')]
    [string]$Action,
    [Parameter(Position = 1)]
    [ValidateSet('block-cancel', 'close-continue', 'notify', 'off', 'pause-once', 'logoff', 'replace')]
    [string]$Case = '',
    # shutdown-lens.exe と sleeper.exe を置いた場所（replace では old\shutdown-lens.exe も）
    [string]$Dir = 'C:\SLTest',
    # VM でなくても動かす（開発機では使わない）
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$exe = Join-Path $Dir 'shutdown-lens.exe'
$oldExe = Join-Path $Dir 'old\shutdown-lens.exe'
$sleeper = Join-Path $Dir 'sleeper.exe'
$caseFile = Join-Path $Dir 'case.json'
$results = Join-Path $Dir 'results.log'
$data = Join-Path $env:LOCALAPPDATA 'ShutdownLens'
$configFile = Join-Path $env:APPDATA 'ShutdownLens\config.toml'
$stateFile = Join-Path $data 'state.json'
$historyFile = Join-Path $data 'history.jsonl'
$logFile = Join-Path $data 'logs\shutdown-lens.log'

function Assert-VM {
    if ($Force) { return }
    $cs = Get-CimInstance Win32_ComputerSystem
    $isVm = ($cs.Model -match 'Virtual|VMware|VirtualBox|KVM|QEMU') -or ($cs.Manufacturer -match 'QEMU|innotek|VMware|Xen')
    if (-not $isVm) {
        throw "VM ではないようです（$($cs.Manufacturer) / $($cs.Model)）。開発機ではシャットダウンを伴うテストをしません。"
    }
}

function Now-Ms { [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() }

function Write-Utf8([string]$Path, [string]$Text) {
    New-Item -ItemType Directory -Force (Split-Path $Path -Parent) | Out-Null
    [IO.File]::WriteAllText($Path, $Text, (New-Object Text.UTF8Encoding $false))
}

function Set-Config([string]$Mode) {
    Write-Utf8 $configFile @"
# vm-test.ps1 が書いた設定（$Case）
mode = "$Mode"

[detect]
include = ["sleeper.exe"]

[close]
grace_seconds = 3
"@
}

function Start-Resident([string]$Path = $exe) {
    if (-not (Get-Process shutdown-lens -ErrorAction SilentlyContinue)) {
        Start-Process $Path | Out-Null
        Start-Sleep 5
    }
}

function Start-Sleeper {
    if (-not (Get-Process sleeper -ErrorAction SilentlyContinue)) {
        Start-Process $sleeper -ArgumentList 3600 | Out-Null
        Start-Sleep 1
    }
}

function Read-State { if (Test-Path $stateFile) { Get-Content $stateFile -Raw | ConvertFrom-Json } }

function Read-LastHistory([int64]$Since) {
    if (-not (Test-Path $historyFile)) { return $null }
    $last = $null
    foreach ($line in Get-Content $historyFile) {
        if (-not $line.Trim()) { continue }
        $e = $line | ConvertFrom-Json
        $t = if ($e.start) { [int64]$e.start } else { [int64]$e.boot }
        if ($t -ge $Since) { $last = $e }
    }
    $last
}

# ログの行のうち、$Since（Unix ミリ秒）より後のもの
function Read-LogSince([int64]$Since) {
    if (-not (Test-Path $logFile)) { return @() }
    Get-Content $logFile | Where-Object {
        if ($_ -match '^(\d{4}-\d\d-\d\dT[\d:.]+Z)') {
            ([DateTimeOffset]::Parse($Matches[1])).ToUnixTimeMilliseconds() -ge $Since
        } else { $false }
    }
}

function Check([string]$What, [bool]$Ok) {
    $line = '{0} {1} {2}: {3}' -f (Get-Date -Format s), ($(if ($Ok) { 'PASS' } else { 'FAIL' })), $Case, $What
    Add-Content $results $line -Encoding utf8
    Write-Host $line -ForegroundColor $(if ($Ok) { 'Green' } else { 'Red' })
    $script:failed = $script:failed -or (-not $Ok)
}

switch ($Action) {
    'status' {
        Get-Process shutdown-lens, sleeper -ErrorAction SilentlyContinue | ForEach-Object { '{0} {1} {2}' -f $_.Id, $_.ProcessName, $_.Path }
        if (Test-Path $stateFile) { "state.json: $(Get-Content $stateFile -Raw)" }
        if (Test-Path $historyFile) { "history (last): $(Get-Content $historyFile | Select-Object -Last 1)" }
        if (Test-Path $caseFile) { "case.json: $(Get-Content $caseFile -Raw)" }
        return
    }
    'prepare' {
        Assert-VM
        if (-not $Case) { throw 'ケースを指定してください' }
        foreach ($f in $exe, $sleeper) { if (-not (Test-Path $f)) { throw "$f がない" } }
        New-Item -ItemType Directory -Force $data | Out-Null
        # 初回の「自動起動しますか」を出さず、再起動の後も常駐が起動するようにする
        New-Item -ItemType File -Force (Join-Path $data 'autostart-asked') | Out-Null
        Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name ShutdownLens -Value "`"$exe`""
        Write-Utf8 $caseFile (@{ case = $Case; prepared_at = (Now-Ms) } | ConvertTo-Json)

        switch ($Case) {
            'block-cancel' {
                Set-Config 'ask'; Start-Resident; Start-Sleeper
                $steps = @(
                    'スタート → 電源 → 再起動 を選ぶ',
                    'Windows の画面に ShutdownLens と、理由に sleeper.exe が出ることを確かめる',
                    '［キャンセル］を押す → デスクトップに戻る',
                    '「閉じてから続行しますか」の確認に［いいえ］',
                    "続けて: .\vm-test.ps1 verify $Case")
            }
            'close-continue' {
                Set-Config 'ask'; Start-Resident; Start-Sleeper
                $steps = @(
                    'スタート → 電源 → 再起動 を選ぶ',
                    '［キャンセル］を押す',
                    '「閉じてから続行しますか」の確認に［はい］ → sleeper が閉じられ、再起動が自動で始まる',
                    "サインインしたら: .\vm-test.ps1 verify $Case")
            }
            'notify' {
                Set-Config 'notify'; Start-Resident; Start-Sleeper
                $steps = @(
                    'スタート → 電源 → 再起動 を選ぶ → 止められずに再起動する',
                    "サインインしたら: .\vm-test.ps1 verify $Case")
            }
            'off' {
                Set-Config 'off'; Start-Resident; Start-Sleeper
                $steps = @(
                    'スタート → 電源 → 再起動 を選ぶ → 止められずに再起動する',
                    "サインインしたら: .\vm-test.ps1 verify $Case")
            }
            'pause-once' {
                Set-Config 'ask'; Start-Resident; Start-Sleeper
                $steps = @(
                    'トレイの ShutdownLens → 一時停止 → 次の 1 回だけ',
                    'スタート → 電源 → 再起動 を選ぶ → 止められずに再起動する',
                    "サインインしたら: .\vm-test.ps1 verify $Case")
            }
            'logoff' {
                Set-Config 'ask'; Start-Resident; Start-Sleeper
                $steps = @(
                    'スタート → アカウント → サインアウト → 止められずにサインアウトする',
                    "サインインしたら: .\vm-test.ps1 verify $Case")
            }
            'replace' {
                if (-not (Test-Path $oldExe)) { throw "$oldExe（古い版）がない" }
                # VM の中なので、動いている常駐は強制終了してよい（古い版から始めるため）
                Get-Process shutdown-lens -ErrorAction SilentlyContinue | Stop-Process -Force
                Start-Sleep 2
                Start-Resident $oldExe
                $steps = @(
                    "$exe を起動する（エクスプローラーでダブルクリック）",
                    'トレイ通知「入れ替えました」が出ることを確かめる',
                    "続けて: .\vm-test.ps1 verify $Case")
            }
        }
        Write-Host "準備できました（$Case）。次の手順で操作してください。" -ForegroundColor Cyan
        $i = 1; foreach ($s in $steps) { Write-Host "  $i. $s"; $i++ }
    }
    'verify' {
        if (-not $Case) { throw 'ケースを指定してください' }
        $prepared = (Get-Content $caseFile -Raw | ConvertFrom-Json)
        if ($prepared.case -ne $Case) { throw "準備したケースは $($prepared.case)（$Case ではない）" }
        $since = [int64]$prepared.prepared_at
        $script:failed = $false
        # 再起動の後は、常駐がレポートと履歴を書くまで少し待つ
        if ($Case -in 'close-continue', 'notify', 'off', 'pause-once') {
            $deadline = (Get-Date).AddSeconds(60)
            while (-not (Read-LastHistory $since) -and (Get-Date) -lt $deadline) { Start-Sleep 2 }
        }
        switch ($Case) {
            'block-cancel' {
                $st = Read-State
                Check '状態ファイルに「止めた」と記録' ($st -and $st.query -and $st.query.decision -eq 'block' -and $st.query.at -ge $since)
                Check '候補に sleeper' ($st -and $st.query -and (($st.query.candidates -join ' ') -match 'sleeper'))
                Check 'キャンセルされた（ending = false）' ($st -and $st.end -and -not $st.end.ending -and $st.end.at -ge $since)
                Check 'sleeper はまだ動いている（［いいえ］なので閉じない）' ([bool](Get-Process sleeper -ErrorAction SilentlyContinue))
            }
            'close-continue' {
                $h = Read-LastHistory $since
                Check '再起動が終わり、履歴に載った' ([bool]$h)
                Check '正常に終わった（normal / slow）' ($h -and $h.outcome -in 'normal', 'slow')
                Check '閉じてから続行した' ($h -and $h.guard -and $h.guard.closed_and_continued)
            }
            'notify' {
                $h = Read-LastHistory $since
                Check '再起動が終わり、履歴に載った' ([bool]$h)
                Check '止めずに記録した（notify）' ($h -and $h.guard -and $h.guard.decision -eq 'notify')
                Check '記録に sleeper' ($h -and $h.guard -and (($h.guard.candidates -join ' ') -match 'sleeper'))
            }
            { $_ -in 'off', 'pause-once' } {
                $h = Read-LastHistory $since
                Check '再起動が終わり、履歴に載った' ([bool]$h)
                Check '正常に終わった（normal / slow）' ($h -and $h.outcome -in 'normal', 'slow')
                Check '止めた記録がない' ($h -and -not ($h.guard -and $h.guard.decision -eq 'block'))
            }
            'logoff' {
                $lines = @(Read-LogSince $since)
                $passed = @($lines | Where-Object { $_ -match 'WM_QUERYENDSESSION lParam=0x80000000: 素通し' })
                $blocked = @($lines | Where-Object { $_ -match 'WM_QUERYENDSESSION: 止める' })
                Check 'サインアウトの問い合わせを素通しした' ($passed.Count -gt 0)
                Check '止めた記録がない' ($blocked.Count -eq 0)
            }
            'replace' {
                $procs = @(Get-Process shutdown-lens -ErrorAction SilentlyContinue)
                Check '常駐は 1 つだけ' ($procs.Count -eq 1)
                Check '動いているのは新しい exe' ($procs.Count -eq 1 -and $procs[0].Path -eq $exe)
                $lines = @(Read-LogSince $since)
                Check 'ログに入れ替えの記録' ([bool]($lines | Where-Object { $_ -match '終了を頼んで入れ替える' }))
            }
        }
        if ($script:failed) {
            Write-Host "FAIL があります。$logFile と state.json を確かめてください。" -ForegroundColor Red
            exit 1
        }
        Write-Host 'すべて PASS' -ForegroundColor Green
        exit 0
    }
}
