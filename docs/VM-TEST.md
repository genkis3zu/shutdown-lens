# VM での結合テスト（Guard）

Guard が本物のシャットダウンで正しく動くかは、開発機では確かめない（CLAUDE.md）。Hyper-V などの Windows 11 VM で、この手順で確かめる。
`scripts/vm-test.ps1` は設定と常駐の準備、結果の確かめだけを行い、シャットダウンは起こさない。再起動やサインアウトはテストする人が行う。設定や Run キーを書く `prepare` は VM でないと動かない（`status` は読むだけ。`verify` は結果を `results.log` に追記し、FAIL があれば終了コード 1）。

## 準備（1 回だけ）

1. 開発機でビルドする

   ```powershell
   cargo build --release
   cargo build --release --example sleeper
   ```

2. VM に `C:\SLTest` を作り、次を置く
   - `target\release\shutdown-lens.exe`
   - `target\release\examples\sleeper.exe`（ウィンドウを持たず、終わらずに動き続けるだけのプロセス）
   - `scripts\vm-test.ps1`
   - （replace のケースだけ）古い版の exe を `C:\SLTest\old\shutdown-lens.exe`
3. VM でチェックポイントを作っておく（ケースの間で戻せるように）
4. PowerShell を開き `cd C:\SLTest`。スクリプトが止められたら `Set-ExecutionPolicy -Scope Process Bypass`

`prepare` は、設定（`mode` とケースごとの値、`include = ["sleeper.exe"]`、`close.grace_seconds = 3`）を書き、Windows の起動時に常駐が始まるよう Run キーに登録し、常駐と sleeper を起動する。

## ケース

各ケースは `.\vm-test.ps1 prepare <ケース>` → 表示される手順で操作 → `.\vm-test.ps1 verify <ケース>`。結果は `C:\SLTest\results.log` に追記される。

| ケース | 操作 | 確かめること |
|---|---|---|
| `block-cancel` | 再起動 → 標準画面で［キャンセル］→ 確認に［いいえ］ | 標準画面に ShutdownLens と sleeper.exe が出る（目で見る）。状態ファイルに「止めた」、`ending = false`。sleeper は動いたまま |
| `close-continue` | 再起動 → ［キャンセル］→ 確認に［はい］ | sleeper が閉じられ、再起動が自動で続く。サインイン後、履歴に「閉じてから続行」、結果が normal / slow |
| `notify` | 再起動 | 止められずに再起動する。履歴に notify と sleeper |
| `off` | 再起動 | 止められずに再起動する。止めた記録がない |
| `pause-once` | トレイから「次の 1 回だけ」→ 再起動 | 止められずに再起動する。止めた記録がない |
| `logoff` | サインアウト | 止められずにサインアウトする。ログに `lParam=0x80000000` の素通しがあり、止めた記録がない |
| `replace` | 古い版が動いている状態で新しい exe を起動 | 常駐は新しい exe の 1 つだけ。トレイ通知「入れ替えました」（目で見る）。ログに入れ替えの記録 |

## スクリプトでは確かめられないもの

- 標準画面（「このアプリがシャットダウンを妨げています」）の見た目と理由文。スクリーンショットを残す
- `ENDSESSION_CRITICAL` と Windows Update による再起動で止めないこと。Windows Update の再起動が来たときに、ログに素通し（Windows Update）が出ているかを見る
- 判定の失敗（遅延・panic）で素通しすること。開発機で `SHUTDOWN_LENS_FAULT=delay|panic|error shutdown-lens --simulate` で確かめる（本物のシャットダウンは起きない）

## 後片づけ

```powershell
shutdown-lens.exe --uninstall      # Run キーを消す
Remove-Item -Recurse $env:LOCALAPPDATA\ShutdownLens, $env:APPDATA\ShutdownLens
```

VM はチェックポイントに戻してもよい。
