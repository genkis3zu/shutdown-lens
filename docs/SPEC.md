# ShutdownLens 仕様書 v0.1（ドラフト）

最終更新: 2026-12-15

## 1. 目的

Windows のシャットダウン・再起動が「止まる／終わらない」ときに、

1. **止まる前に**：原因になりそうなプロセスを名前で教え、キャンセルしてデスクトップに戻れるようにする
2. **止まった後に**：次の起動時に「前回どこで、何が止めていたか」をレポートする

ことで、困っている人が自力で原因を特定・対処できるようにする。

収益化はしない。無料・オープンソースで配布し、信頼して入れてもらえる品質を目指す。

## 2. 背景（作者の実例 2026-12-15）

- 13:19:51 スタートメニューから再起動 → 完了せず、13:31 に強制電源断（System: Kernel-Power 41）
- 通常は「1074（シャットダウン開始）→ 6006（イベントログ停止）」が 15〜30 秒。今回は 6006 もサービス停止の記録もなし ＝ アプリを閉じる段階で停止
- 記録は 2 件のみ
  - 13:19:55 `winsrvext` 100：uv キャッシュ内の python.exe（blender-mcp の MCP サーバー）がシャットダウンを遅延
  - 13:23:16 `DistributedCOM` 10010：ウィジェット（Dsh Activator）が時間内に応答せず
- 問題の核心：**ウィンドウを持たないプロセス**（MCP サーバー、開発用サーバー、常駐スクリプト）は、Windows 標準の「このアプリがシャットダウンを妨げています」画面に表示されず、キャンセルもできない（Microsoft Docs「Shutdown Changes for Windows Vista」：コンソールアプリや見えるウィンドウを持たないアプリはシャットダウンを取り消せない）
- 既存ツールは「事後に見る」（NirSoft ShutdownPerformanceView、Windows Performance Recorder）か「シャットダウンを丸ごと止める」（ShutdownGuard 等）のどちらかで、**止まる前に名前を出す＋止まった後に原因を出す**を両方やるものはない

## 3. 対象ユーザー

- 開発者（AI エージェント、MCP サーバー、Node/Python の開発サーバーを常時動かしている人）
- 一般ユーザー（周辺機器ユーティリティ、ゲームランチャー等で止まる人）
- 管理者権限を持たない／使いたくない人

## 4. 機能

### 4.1 Guard：止まる前に教える（常駐）

**しくみ**

- 非表示のトップレベルウィンドウを 1 つ持つ（メッセージ専用ウィンドウは `WM_QUERYENDSESSION` を受け取れないので使わない）
- `SetProcessShutdownParameters(0x3FF, 0)` で、アプリの中で最初にシャットダウン通知を受け取る
- `WM_QUERYENDSESSION` を受けたら、その場で「残っていると止まりそうなプロセス」を判定する（4.4）
- 見つかったら `ShutdownBlockReasonCreate` で理由文を登録し、`FALSE` を返す
  - Windows 標準の画面に「ShutdownLens：blender-mcp（python.exe）ほか 2 件が残っています」と表示される
  - ユーザーは「キャンセル」でデスクトップに戻る、または「とにかくシャットダウン」で続行できる
- キャンセル後、トレイ通知で選択肢を出す
  - 「閉じてから続行」：対象プロセスを順に終了（ウィンドウがあれば `WM_CLOSE` → 猶予秒 → `TerminateProcess`）し、元の操作（シャットダウン／再起動）をやり直す
  - 「そのまま」：何もしない
- 元の操作の種類（シャットダウンか再起動か）は、直近の System ログ 1074 から取る（`WM_QUERYENDSESSION` 自体には含まれないため）

**止めない条件（必ず素通しする）**

- `lParam` に `ENDSESSION_CRITICAL` が立っている（止められない／止めてはいけない）
- `lParam` に `ENDSESSION_LOGOFF` が立っている（サインアウト。対象はシャットダウンと再起動だけにする）
- `lParam` に `ENDSESSION_CLOSEAPP` が立っている（インストーラーの Restart Manager などが、アプリを閉じるよう求めている）
- 直近 1074 の発行元が Windows Update 系（`MoUsoCoreWorker.exe`、`MoNotificationUx.exe` の計画済み理由コード、`TrustedInstaller.exe`）で、設定 `block_on_update_restart = false`（既定）
- モードが `notify` または `off`
- 判定処理が時間切れ（4.6）・エラー・panic

### 4.2 Report：止まった後に教える（起動時）

- 起動時（ログオン時の自動起動）に、前回のシャットダウンがどう終わったかを判定する
- 読むのは System ログ（管理者権限なしで読めることを作者の PC で確認済み）と、自分の状態ファイル（4.3）

**判定**

| 前回の状態 | 判定条件 | 表示 |
|---|---|---|
| 正常 | 1074 の後に 6006 がある | 所要時間（秒）。閾値（既定 60 秒）超えなら「遅かった」として遅延要因も表示 |
| 止まった | 1074 の後に 6006 がなく、今回の起動で 41 / 6008 | 「前回のシャットダウンは完了しませんでした」＋原因候補 |
| 操作なしで落ちた | 1074 がなく 41 / 6008 | 「フリーズまたは電源断」（シャットダウンの問題ではない旨を明記） |

**判定の細部**（v0.1 で実装）

- 「前回の起動中」は、ひとつ前の 6005 から今回の起動処理の始まりまで。Kernel-Power 41 は起動処理の早い時刻で記録されるため、今回の 6005 より前に並ぶ（2026-12-15 の実例で 13 秒前）
- 1074 が 120 秒以内に続けて記録されたら、ひとつの操作とみなし、最初の 1074 を開始時刻にする
- 止まったときの終わりの時刻は、41 の `PowerButtonTimestamp`（電源ボタンを押した時刻、FILETIME）。0 なら今回の起動の時刻を使う
- 1074 の `param5`（操作の種類）は OS の言語で書かれる。日本語版は「再起動」「電源を切る」。判別できなければその文言をそのまま出す
- 高速スタートアップ：作者の PC（`HiberbootEnabled = 1`）で「電源を切る」でも 6006 → 6005 が記録されることを確認（2026-11〜12 のログ）。ほかの PC では未確認
- v0.1 には状態ファイルがないため、下の「止まった段階の推定」は v0.2 以降

**止まった段階の推定**（自分の状態ファイルの記録を使う）

- `QUERYENDSESSION` を受けていない → シャットダウン開始直後、またはアプリ通知の前
- `QUERYENDSESSION` は受けたが `ENDSESSION` を受けていない → **アプリを閉じる段階**で停止
- `ENDSESSION` は受けたが 6006 がない → **サービス／システムの停止段階**で停止

**拾うイベント**（1074 〜 終了までの範囲）

| ログ / ソース | ID | 意味 |
|---|---|---|
| System / winsrvext | 100 | プロセスがシャットダウンを遅延（パスと ms） |
| System / Service Control Manager | 7043, 7011, 7009 | サービスが止まらない／タイムアウト |
| System / DistributedCOM | 10010 | COM サーバーが応答しない |
| System / Application Popup | 26 | アプリのエラーダイアログ |
| Application / Application Hang | 1002 | アプリのハング |
| Microsoft-Windows-Diagnostics-Performance/Operational | 200〜203 | 読める場合のみ（通常は管理者権限が必要） |

**出力**

- トレイのバルーン通知（`Shell_NotifyIconW` の `NIF_INFO`。Windows 10/11 ではトーストとして表示され、AUMID 登録は不要）
- クリックで HTML レポートを既定ブラウザーで開く（`%LOCALAPPDATA%\ShutdownLens\reports\YYYYMMDD-HHMMSS.html`）
- レポートには「フォーラムや AI に貼る用」のテキストコピー欄を付ける（個人情報になりうるユーザー名は伏せる：自分のプロファイルのパスは文字列のどこにあっても `%USERPROFILE%`（直後がパスの区切りか終わりのときだけ）、ほかの `\Users\名前` は次の区切りまで丸ごと `<user>`（漏らすより伏せすぎる側に倒す）。エラーダイアログの本文など、外から来た文字列すべてに適用する）

### 4.3 History：履歴

- シャットダウンごとに 1 行の JSON を `%LOCALAPPDATA%\ShutdownLens\history.jsonl` に追記
  - 開始時刻、終了時刻、所要秒、結果（正常／遅い／停止）、遅延プロセス一覧、Guard の介入有無
- 状態ファイル `state.json`：`QUERYENDSESSION` / `ENDSESSION` を受けた時刻と、その時点の検出結果。受信のたびに書いて `FlushFileBuffers`
- 履歴から「繰り返し遅延させているプロセス」を数え、4.4 の学習リストに提案する

### 4.4 検出ロジック

**候補**：現在のユーザーと同じセッションのプロセスのうち、次のいずれかに当てはまるもの

1. 設定の `include`（exe 名、またはパスの glob）に一致
2. 学習リスト（過去の winsrvext 100 に 2 回以上出たもの。ユーザーが承認したもののみ）に一致
3. 既定のヒューリスティック：インタープリター系の exe（`python.exe` `pythonw.exe` `node.exe` `bun.exe` `deno.exe` `uv.exe` `uvx.exe` `java.exe` `javaw.exe` `dotnet.exe` `ruby.exe` `php.exe`）で、**見えるトップレベルウィンドウを持たない**もの

**除外**：`ignore` に一致、`%SystemRoot%` 配下、自分自身、別ユーザー／別セッション

- 先にセッションを確かめ、次にプロセストークンのユーザー SID が自分と同じかを確かめる。どちらも一致したものだけ、パスとコマンドラインを読む（確かめられなければ除外）
- プロセス列挙やウィンドウ列挙がエラーになったら、途中までの結果は使わない（Guard は素通し）

**止めるものと、一覧に出すだけのもの**（2026-12-15 決定。v0.2 から）

3 のヒューリスティックだけで止めると、作者の PC では常時 38 個が当てはまり（Claude の MCP サーバー 20、Stream Deck のプラグイン 8、Obsidian 経由 4、ComfyUI 2 など）、毎回のシャットダウンを止めてしまう。一方、過去 30 日に winsrvext 100 に出たインタープリターは 4 つ（mail-hub-mcp、windows-mcp、blender-mcp、ComfyUI の python）で、どれも 1 回 5 秒だった。そこで候補を 2 段に分ける。

| 段 | 条件 | Guard |
|---|---|---|
| 止める | 3 に当てはまり、かつ exe のパスが過去 30 日の winsrvext 100 に出ている（実績あり） | 止めて理由文に名前を出す |
| 見張り | 3 に当てはまるが、実績はない | 止めない。「今チェック」と `check` で一覧に出す |

- 実績はパスで照合する（大文字小文字は区別しない）。常駐の開始時にイベントログから読む（シャットダウンのたびに再起動するので、それで最新になる）
- インタープリター以外の常連（Steam の steamwebhelper、Logi Options+ の agent 等）は、ここでは対象にしない。v0.3 の学習リスト（承認制）で扱う
- 1・2（`include`・学習リスト）は v0.3 で「止める」段に入れる

**表示名の作り方**（人が見て分かる名前にする）

- コマンドラインからスクリプト名／パッケージ名を取る（例：`...\Scripts\blender-mcp` → `blender-mcp`、`server.py` の親フォルダー名 `mail-hub-mcp`）
- 取れなければ exe 名＋親プロセス名（例：`python.exe（親: claude.exe）`）
- コマンドラインは `NtQueryInformationProcess(ProcessCommandLineInformation)` で `PROCESS_QUERY_LIMITED_INFORMATION` 権限のみで取得。失敗したら exe パスだけで判定
- 表示名は改行などの制御文字を空白にし、80 文字までにする（理由文やログを 1 行に保つ）

### 4.5 その他の機能

- **今シャットダウンしたら止まる？**（トレイメニュー／`shutdown-lens check`）：現時点で 4.4 に該当するプロセスを一覧表示
- **一時停止**：次の 1 回だけ／今日だけ Guard を無効化
- **CLI**：`check` `report --last` `history` `doctor`（環境診断）`--uninstall`
- **`--simulate`**（開発・確認用）：自分のウィンドウに `WM_QUERYENDSESSION` を送り、Guard が止めるか素通しするか、理由文、かかった時間を表示する。本物のシャットダウンは起こさない。`--critical` / `--logoff` で `lParam` を変えられる。環境変数 `SHUTDOWN_LENS_FAULT=delay|panic|error` で判定処理にわざと失敗を入れ、素通しすることを確かめられる（`--simulate` のときだけ有効）

### 4.6 トレイ UI

- アイコンは常に表示（存在を忘れないため）。状態で色を変える（監視中／一時停止／前回停止あり）
- トレイアイコンを出せていない間（起動直後でタスクバーがまだない等）は、Guard は止めない。出せた時点から止める
- 「今チェック」は別スレッドで行う（UI スレッドは常にシャットダウンの問い合わせにすぐ答えられるようにする）。完了の知らせを取りこぼしても、次の「今チェック」で結果を拾う。30 秒たっても終わらないものは見捨ててやり直せる
- メニュー：状態表示、今チェック、前回のレポート、履歴、設定ファイルを開く、一時停止、スタートアップ登録 ON/OFF、終了
  - v0.2 では状態表示、今チェック、前回のレポート、スタートアップ登録 ON/OFF、終了。履歴・設定・一時停止は v0.3
- アイコンは exe の中で描く（画像ファイルを持たない）。exe 自体のアイコンも同じ描き方で build.rs が作る
- Guard で止めてキャンセルされたら（`WM_ENDSESSION` が FALSE）、トレイ通知で「止めたこと」と対象の名前を出す（v0.2）。「閉じてから続行」は v0.3

## 5. 非機能要件（信頼性）

| 項目 | 要件 |
|---|---|
| フェイルオープン | どんなエラー・panic・時間切れでも**シャットダウンを妨げない**。最重要原則 |
| 応答時間 | `WM_QUERYENDSESSION` の判定は 300ms 以内を目標、1 秒で打ち切って素通し。1 秒は問い合わせを受けた時刻から数え、理由文の登録まで含める（登録の時点で過ぎていたら取り消して素通し）。UI スレッドでは時間のかかる処理（ブラウザーで開く、レジストリ、ダイアログ、プロセスの走査）をせず、別スレッドに回す |
| 権限 | 管理者権限不要（マニフェスト `asInvoker`）。ドライバー・サービスは入れない |
| 通信 | ネットワーク通信なし。HTTP 系クレートを依存に入れない（`cargo-deny` で禁止） |
| データ収集 | テレメトリなし。データはすべてローカル |
| 負荷 | 常駐メモリ 15MB 以下、待機時 CPU ほぼ 0（ポーリングしない、イベント駆動） |
| 多重起動 | 名前付き mutex で 1 つだけ |
| アンインストール | exe と `%LOCALAPPDATA%\ShutdownLens` を消し、Run キーを消せば完全に消える。`--uninstall` で Run キー削除 |
| 言語 | 日本語・英語（OS の UI 言語で自動選択） |
| 対応 OS | Windows 10 22H2 / Windows 11（x64、ARM64 は v1.0 以降） |

## 6. 技術構成

- Rust stable（edition 2024）、ターゲット `x86_64-pc-windows-msvc`
- Win32 API は `windows` クレート（Microsoft 公式）。GUI フレームワークは使わず、トレイとウィンドウは Win32 直書き
- その他の依存は最小限：`roxmltree`（イベントの XML を読む）`tracing` `tracing-subscriber` `anyhow` `thiserror`。v0.3 で `serde` `serde_json` `toml`（履歴・設定）
  - ログの 1MB × 3 世代の切り替えは自前で書く（`tracing-appender` は大きさでの切り替えがないため使わない）
  - ログのファイル書き込みは専用のスレッドで行う。ログを出す側はディスクを待たず、追いつかないときはそのログを捨てる（シャットダウンの応答を遅らせないため）
  - 日時の計算も自前（`time.rs`）。表示用の現地時刻への変換だけ OS を呼ぶ
- ビルド時だけの依存：`embed-resource`（exe にバージョン情報とマニフェストを埋め込む。8.1）
- exe はウィンドウズ サブシステム（ログオン時にコンソール窓を出さない）。CLI として使うときは親のコンソールにつなぐ（`AttachConsole`）。PowerShell はこの種の exe の終了を待たないので、出力がプロンプトの後に出ることがある
- 自動起動：`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`（初回起動時にユーザーに確認）
- 設定：`%APPDATA%\ShutdownLens\config.toml`

```toml
mode = "ask"                  # ask | notify | off
block_on_update_restart = false
slow_threshold_seconds = 60

[detect]
interpreters = ["python.exe", "pythonw.exe", "node.exe", "bun.exe", "deno.exe", "uv.exe", "uvx.exe", "java.exe", "javaw.exe", "dotnet.exe", "ruby.exe", "php.exe"]
include = []                  # 追加で見張る exe 名やパス（glob）
ignore = []                   # 絶対に報告しないもの

[close]
grace_seconds = 5
```

### モジュール構成

```
src/
  main.rs          エントリポイント、単一インスタンス
  lib.rs           モジュールの宣言（unsafe はクレート全体で禁止し sys だけ許可）
  cli.rs           引数解析（純粋関数）
  guard.rs         WM_QUERYENDSESSION で止めるか素通しするか（判定は別スレッド、1 秒で打ち切り）
  detect.rs        候補プロセスの判定と表示名（純粋関数）
  event.rs         イベント 1 件と、その XML の読み取り（純粋関数）
  report.rs        イベント列 → レポートの判定（純粋関数）
  render.rs        レポート → 通知文・テキスト・HTML（純粋関数）
  eventlog.rs      EvtQuery で System/Application ログを読む
  time.rs          UTC の時刻と暦の計算（純粋関数）
  history.rs       history.jsonl / state.json（v0.3）
  tray.rs          常駐：トレイアイコン、メニュー、Guard、起動時の通知、自動起動、--simulate
  icon.rs          アイコンの絵（純粋関数。build.rs も exe のアイコンを作るのに使う）
  reports.rs       判定して HTML を保存する（CLI と常駐で共通）
  config.rs        設定の読み書き（v0.3）
  i18n.rs          文言
  paths.rs         データの置き場所
  logging.rs       ログ（1MB × 3 世代）
  sys/             unsafe な Win32 呼び出しはすべてここに閉じ込める（常駐ウィンドウは sys/window.rs、プロセス一覧は sys/process.rs）
```

## 7. テスト方針

- **report の判定**：作者の PC のログを XML で書き出してフィクスチャにする（12-15 停止、12-08 遅延、11-28 フリーズ、正常日）。イベント列 → レポートの純粋関数として単体テスト
- **detect の判定**：プロセス一覧のスナップショット（JSON）を入力にした単体テスト
- **Guard の結合テスト**：Hyper-V の Windows 11 VM で実施（実機ではシャットダウンを伴うテストをしない）
  - ウィンドウなしで終了しないダミーの Python／Node を起動 → シャットダウン → 標準画面に名前が出る → キャンセルで戻れる
  - `ENDSESSION_CRITICAL` 相当、Windows Update 再起動では止めないこと
  - 判定処理にわざと遅延・panic を入れ、素通しすること（フェイルオープンの確認）
- **ウイルス対策ソフト**：Microsoft Defender と Norton で誤検知されないか、リリースごとに確認（8.1）
- CI：`cargo fmt --check`、`cargo clippy -- -D warnings`、`cargo test`、`cargo deny check`、`cargo audit`

## 8. 配布と信頼

- GitHub で公開（ライセンス：MIT OR Apache-2.0）
- リリースは GitHub Actions でソースからビルドし、SHA256 と GitHub の Build Provenance（`actions/attest-build-provenance`）を添付
- コード署名：署名がないと SmartScreen とウイルス対策ソフトに止められやすい。次の順で検討（**要確認**）
  1. Microsoft Artifact Signing（月 9.99 ドル。2025 年時点で米国・カナダ以外の個人は申し込めなかった報告あり。日本の個人で使えるか確認）
  2. オープンソース向けの無料署名サービス（SignPath Foundation 等。条件を確認）
  3. 一般の OV コード署名証明書
- 配布形態：ポータブル zip（exe 1 個）→ winget 登録（`microsoft/winget-pkgs`）
- README に「何をするか／しないか」「通信しない」「消し方」「既知の限界」を明記

### 8.1 ウイルス対策ソフトの誤検知対策

署名がなく、使っている人が少ない新しい exe は、それだけで疑われやすい（Norton の `WS.Reputation.1` など、評判による判定）。
それに加えて、この exe は「Run キーで自動起動」「非表示のウィンドウ」「他のプロセスを終了する」を行うので、動きによる判定にも引っかかりうる。

exe の作り方で行うこと

- バージョン情報（製品名・説明・発行元・元のファイル名）とマニフェスト（`asInvoker`）を必ず埋め込む（v0.1 で実施）。アイコンも入れる（v0.2）
- UPX などの圧縮・難読化をしない。API を `GetProcAddress` で隠して呼ばない
- 怪しく見える動きは、ユーザーの操作があったときだけ行う：Run キーの登録は確認してから、プロセスの終了は「閉じてから続行」を押したときだけ。トレイアイコンは常に表示する（4.6）
- コマンドラインの取得は `NtQueryInformationProcess(ProcessCommandLineInformation)` を使い、他のプロセスのメモリを読まない（4.4）

リリースのたびに行うこと

- 署名（8 章）。署名があると評判がファイルごとではなく署名者に積み上がる
- Norton と Microsoft に誤検知として提出する（Norton：submit.norton.com、Microsoft：Security Intelligence のファイル提出）。提出は作者が行う
- Norton の検出名を記録する。`WS.Reputation.1` は評判（署名・提出で改善）、`Heur.AdvML.*` は機械学習（バージョン情報・署名・提出）、`SONAR.*` は動き（設計の見直し）

開発中の対策（作者の PC）

- ビルド途中の exe（`build_script_build.exe`、テスト用 exe）はビルドのたびに新しく作られ、評判による判定に毎回引っかかる
- `~/.cargo/config.toml` の `build.build-dir` でこれらを 1 か所（`D:\Dev\.cargo-build`）にまとめ、ウイルス対策ソフトの除外はそのフォルダーだけにする。完成品の `target\release\shutdown-lens.exe` は除外しないので、誤検知されるかを手元で確かめられる

## 9. 既知の限界（README にも書く）

- Guard の 1 秒の期限は、理由文の登録（`ShutdownBlockReasonCreate`）など OS の呼び出しそのものを途中で打ち切れない。呼び出しから戻った時点で期限を過ぎていれば、取り消して素通しする
- カーネルやドライバーが原因で固まる場合は元に戻せない。次回起動時のレポートのみ
- `ENDSESSION_CRITICAL` や強制シャットダウン（`shutdown /f` 等）は止められない
- 管理者権限で動くプロセスや別ユーザーのプロセスは終了できない（報告のみ）
- Windows 標準画面に独自ボタンは追加できない（理由文のみ）。「閉じてから続行」はキャンセル後のトレイ通知で行う
- ヒューリスティックは誤検出しうる（意図的に動かしている開発サーバー等）→ `ignore` で除外

## 10. マイルストーン

| 版 | 中身 | 目安 |
|---|---|---|
| v0.1 | Report（起動時レポート、CLI、HTML）。シャットダウンに触れないので安全 | 1 週目 |
| v0.2 | Guard（検出 → 理由文 → キャンセルで復帰）＋トレイ | 2 週目 |
| v0.3 | 閉じてから続行、履歴、学習リスト、一時停止、日英対応、設定 | 3 週目 |
| v1.0 | 署名、winget、英語 README、VM での結合テスト一式 | 4 週目 |

## 11. 未決事項

- 名前（仮：ShutdownLens）
- コード署名の方法（8 章）
- ウィンドウを持つアプリ（Steam、Logi Options+ 等）も Guard の対象にするか。Windows 標準画面に出るので v0.x では対象外、履歴での報告のみとする案