# ShutdownLens（仮）

Windows のシャットダウンや再起動が「止まる」「終わらない」ときに、

- **止まる前に**：原因になりそうなプロセスを名前で教え、キャンセルして作業に戻れるようにします
- **止まった後に**：次に起動したとき、前回どこで何が止めていたかをレポートします

特に、Windows 標準の「このアプリがシャットダウンを妨げています」画面に出てこない、**ウィンドウを持たないプロセス**（MCP サーバー、Node/Python の開発サーバー、常駐スクリプトなど）に名前を付けて知らせるのが目的です。

> **開発中です（v0.3、正式リリース前）。** 配布用の exe はまだありません。使うときはソースからビルドしてください（[ビルド](#ビルド)）。

English summary is [at the bottom](#english).

## 約束すること

- 管理者権限は要りません
- ネットワーク通信をしません。データはすべてあなたの PC の中だけです
- ドライバーやサービスを入れません。exe とデータフォルダーを消せば完全に消えます
- 調子が悪いときは何もしない側に倒れます。判定が 1 秒以内に終わらない、エラーになる、panic する、のどれでもシャットダウンを止めません

## できること

### 止まった後に：レポート

起動時に Windows のイベントログを読み、前回のシャットダウンがどう終わったかを判定します。

| 前回の状態 | 判定のしかた |
|---|---|
| 正常 | シャットダウン開始（1074）の後にイベントログ停止（6006）がある。60 秒を超えたら「遅かった」 |
| 止まった | 1074 の後に 6006 がなく、次の起動で予期しない電源断（41 / 6008）が記録された |
| 操作なしで落ちた | 1074 がなく 41 / 6008 がある（フリーズや電源断。シャットダウンの問題ではない） |

問題があればトレイに通知し、クリックで HTML レポートを開きます。レポートには、シャットダウンを遅らせたプロセス（winsrvext 100）、止まらなかったサービス、応答しなかったアプリなどが並びます。フォーラムや AI に貼るためのテキストも付いています。パス中のユーザー名は `%USERPROFILE%` に置き換えます。

### 止まる前に：Guard

常駐し、シャットダウン・再起動の直前に「残っていると止まりそうなプロセス」を調べます。見つかったら Windows 標準の画面に理由文を出して止めるので、「キャンセル」で作業に戻るか、「とにかくシャットダウン」で続けるかを選べます。

止めるのは、次のどれかに当てはまるプロセスが動いているときだけです。

1. インタープリター（`python.exe` `node.exe` `uv.exe` `java.exe` など）で、見えるウィンドウを持たず、同じ exe が過去 30 日にシャットダウンを遅らせた記録（イベントログの winsrvext 100）がある
2. 設定ファイルの `include` に書いたもの
3. 学習リストで「見張る」と答えたもの（繰り返しシャットダウンを遅らせている exe を、トレイのメニューから 1 件ずつ聞きます）

インタープリターでも記録のないもの（Stream Deck のプラグインなど）は止めずに、「今チェック」で一覧に出すだけです。次の場合は止めません：止めてはいけないシャットダウン（`ENDSESSION_CRITICAL`）、サインアウト、インストーラーからの「アプリを閉じて」という要求、Windows Update による再起動、一時停止中、設定で `mode = "notify"` か `"off"` のとき。

止めた後に「キャンセル」すると、**閉じてから続行**するかを聞きます。「はい」で対象のプロセスを閉じ（ウィンドウがあれば先に閉じるよう頼み、残っていれば強制終了）、元の操作（再起動・シャットダウン）をやり直します。

## 使い方

| コマンド | すること |
|---|---|
| `shutdown-lens` | 常駐する（トレイ）。前回のシャットダウンに問題があれば通知する。初回だけ、Windows の起動時に自動で開始するか聞く |
| `shutdown-lens report [--open] [--out <file>]` | 前回のシャットダウンのレポートを表示し、HTML を保存する |
| `shutdown-lens check` | 今シャットダウンしたら止めるプロセスと、見張っているプロセスを、理由付きで一覧にする |
| `shutdown-lens history` | シャットダウンの履歴を表示する |
| `shutdown-lens doctor` | 動作環境を診断する（設定の読み込み、イベントログ、自動起動、高速スタートアップなど） |
| `shutdown-lens --simulate [--critical\|--logoff]` | シャットダウンの問い合わせを自分のウィンドウに送り、止めるかを確かめる（本物のシャットダウンは起きない） |
| `shutdown-lens --uninstall` | Windows の起動時の自動開始を解除する |

トレイアイコンを右クリックすると、次のものが使えます：今シャットダウンしたら止まる？／前回のレポートを開く／履歴を開く／見張りの候補（あるときだけ）／一時停止（次の 1 回だけ・今日だけ）／設定ファイルを開く／Windows の起動時に開始する／終了。アイコンは、監視中は青、前回のシャットダウンに問題があったときは橙、一時停止中は灰色です。

exe はコンソール窓を出さない種類で作っているので、PowerShell から CLI として使うと、出力がプロンプトの後に表示されることがあります。

### 設定

トレイのメニューの「設定ファイルを開く」で、説明付きの `%APPDATA%\ShutdownLens\config.toml` が開きます（なければ作ります）。書き換えは再起動しなくても次のシャットダウンから効きます。書き方を間違えると既定の設定で動き、トレイ通知で知らせます。

```toml
mode = "ask"                  # ask（止める）| notify（止めずに記録だけ）| off（何もしない）
block_on_update_restart = false
slow_threshold_seconds = 60

[detect]
include = ['my-server.exe']                               # いつでも止めるもの（exe 名かパス。* と ? が使える）
ignore = ['C:\Users\*\AppData\Roaming\Elgato\StreamDeck\*']  # 絶対に止めないもの

[close]
grace_seconds = 5             # 閉じてから続行で、強制終了するまで待つ秒数
```

## 動作環境

- Windows 10 22H2 / Windows 11（x64）

## ビルド

必要なもの：Rust stable（`x86_64-pc-windows-msvc`）、Visual Studio Build Tools（C++）と Windows SDK

```powershell
git clone https://github.com/genkis3zu/shutdown-lens.git
cd shutdown-lens
cargo build --release
# target\release\shutdown-lens.exe ができる
```

開発用のコマンド

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
cargo deny check
```

署名していない新しい exe は、ウイルス対策ソフトに疑われることがあります（自分でビルドしたものも同じです）。対策の方針は [docs/SPEC.md](docs/SPEC.md) の 8.1 にあります。

## 置くファイル

| 場所 | 中身 |
|---|---|
| `%LOCALAPPDATA%\ShutdownLens\reports\` | HTML レポート（シャットダウンごとに 1 つ） |
| `%LOCALAPPDATA%\ShutdownLens\logs\` | 動作ログ（1MB × 3 世代） |
| `%LOCALAPPDATA%\ShutdownLens\history.jsonl`、`history.html` | シャットダウンの履歴 |
| `%LOCALAPPDATA%\ShutdownLens\state.json` | シャットダウン直前の Guard の記録（止まった段階の推定に使う） |
| `%LOCALAPPDATA%\ShutdownLens\learned.json` | 学習リスト（見張る・見張らないと答えた exe） |
| `%LOCALAPPDATA%\ShutdownLens\pause.json` | 一時停止の状態 |
| `%LOCALAPPDATA%\ShutdownLens\autostart-asked` | 自動起動をすでに聞いたことの印 |
| `%APPDATA%\ShutdownLens\config.toml` | 設定（「設定ファイルを開く」を使ったときだけ） |

これらは手元で使うためのファイルで、実際のパス（ユーザー名を含む）がそのまま入っています。人に見せるときは、レポートの「フォーラムや AI に貼る用」の欄や `history` の表示を使ってください（ユーザー名を伏せてあります）。
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` の `ShutdownLens` | 自動起動（選んだときだけ） |

## 消し方

1. トレイアイコンを右クリックして「終了」
2. `shutdown-lens --uninstall`（自動起動を解除）
3. exe と `%LOCALAPPDATA%\ShutdownLens`、`%APPDATA%\ShutdownLens` を削除

## 既知の限界

- カーネルやドライバーが原因で固まった場合は元に戻せません（次の起動時のレポートのみ）
- 強制シャットダウン（`shutdown /f` など）や、止めてはいけないシャットダウンは止められません
- Windows 標準の画面に独自のボタンは足せません（理由文だけです）
- 過去にシャットダウンを遅らせた記録は、1 回 5 秒程度のものがほとんどです。長く止まる原因が別にある場合、Guard では防げません
- 高速スタートアップを有効にしている PC での判定は、作者の PC 1 台でしか確かめていません
- Guard が実際のシャットダウンを止める動作と、閉じてから続行でシャットダウンをやり直す動作は、まだ仮想マシンで確かめていません
- 管理者権限で動いているプロセスは、閉じてから続行で閉じられません（そのときはシャットダウンをやり直さず、知らせます）

まだないもの（予定）：署名済みの配布と winget（v1.0）。詳しくは [docs/SPEC.md](docs/SPEC.md) の 10 章。

## 仕様と開発

- 仕様：[docs/SPEC.md](docs/SPEC.md)
- 開発のルール：[CLAUDE.md](CLAUDE.md)
- テストには作者の PC のイベントログ（ユーザー名・コンピューター名・SID は伏せたもの）を使っています：`tests/fixtures/`
- 脆弱性の報告：[SECURITY.md](SECURITY.md)

## ライセンス

MIT または Apache-2.0 のどちらかを選べます（[LICENSE-MIT](LICENSE-MIT)、[LICENSE-APACHE](LICENSE-APACHE)）。

---

## English

ShutdownLens is a small Windows tray app (work in progress, v0.3, no release yet) that helps when a shutdown or restart gets stuck.

- **After a stuck shutdown**, it reads the Windows event log at the next start and reports how the last shutdown ended (normal, slow, stuck, or a crash without a shutdown), with the processes that delayed it.
- **Before a shutdown**, it holds the shutdown with a reason on the standard Windows screen when a windowless interpreter (`python.exe`, `node.exe`, …) that has delayed a shutdown in the last 30 days is still running. You can cancel and close it, or shut down anyway.

It needs no administrator rights, makes no network connections, installs no driver or service, and never blocks a shutdown when its own check fails, panics or takes longer than one second.

Build with `cargo build --release` (Rust stable, MSVC build tools and the Windows SDK). After you cancel a held shutdown, it can close those processes and restart the shutdown for you. Settings live in `%APPDATA%\ShutdownLens\config.toml` (modes, include and ignore lists). Commands: `shutdown-lens` (tray), `report`, `check`, `history`, `doctor`, `--simulate`, `--uninstall`. The UI is available in Japanese and English (chosen from the Windows display language).

Licensed under either MIT or Apache-2.0.
