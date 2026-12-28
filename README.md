# ShutdownLens（仮）

Windows のシャットダウンや再起動が「止まる」「終わらない」ときに、

- **止まる前に**：原因になりそうなプロセスを名前で教え、キャンセルして作業に戻れるようにします
- **止まった後に**：次に起動したとき、前回どこで何が止めていたかをレポートします

特に、Windows 標準の「このアプリがシャットダウンを妨げています」画面に出てこない、**ウィンドウを持たないプロセス**（MCP サーバー、Node/Python の開発サーバー、常駐スクリプトなど）に名前を付けて知らせるのが目的です。

> **開発中です（v0.4、正式リリース前）。** 配布用の zip は GitHub の [Releases](https://github.com/genkis3zu/shutdown-lens/releases) にあります（署名はまだありません）。ソースからもビルドできます（[ビルド](#ビルド)）。

The English version is [at the bottom](#english).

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

インタープリターでも記録のないもの（Stream Deck のプラグインなど）は止めずに、「今チェック」で一覧に出すだけです。次の場合は止めません：止めてはいけないシャットダウン（`ENDSESSION_CRITICAL`）、サインアウト、インストーラーからの「アプリを閉じて」という要求、Windows Update による再起動（設定で `block_on_update_restart = true` にしたときは止めます）、一時停止中、設定で `mode = "notify"` か `"off"` のとき。

止めた後に「キャンセル」すると、**閉じてから続行**するかを聞きます。「はい」で対象のプロセスを閉じ（ウィンドウがあれば先に閉じるよう頼み、残っていれば強制終了）、元の操作（再起動・シャットダウン）をやり直します。

## 使い方

| コマンド | すること |
|---|---|
| `shutdown-lens` | 常駐する（トレイ）。前回のシャットダウンに問題があれば通知する。初回だけ、Windows の起動時に自動で開始するか聞く |
| `shutdown-lens report [--open] [--out <file>]` | 前回のシャットダウンのレポートを表示し、HTML を保存する |
| `shutdown-lens check` | 今シャットダウンしたら止めるプロセスと、見張っているプロセスを、理由付きで一覧にする（同じものは 1 行にまとめ、`×3` のように数を付ける） |
| `shutdown-lens history` | シャットダウンの履歴を表示する |
| `shutdown-lens doctor` | 状態と設定を表示する（動いている常駐の版と場所、効いている設定と既定値から変えたもの、イベントログ、自動起動、高速スタートアップなど） |
| `shutdown-lens --simulate [--critical\|--logoff]` | シャットダウンの問い合わせを自分のウィンドウに送り、止めるかを確かめる（本物のシャットダウンは起きない） |
| `shutdown-lens --uninstall` | Windows の起動時の自動開始を解除する |
| `shutdown-lens --help` / `--version` | 使い方／版を表示する |

トレイアイコンを右クリックすると、次のものが使えます：状態と設定／今シャットダウンしたら止まる？／前回のレポートを開く／履歴を開く／見張りの候補（あるときだけ）／一時停止（次の 1 回だけ・今日だけ）／設定ファイルを開く／Windows の起動時に開始する／終了。アイコンは、監視中は青、前回のシャットダウンに問題があったときは橙、一時停止中は灰色です。アイコンにマウスを載せると版と状態が出ます。

「状態と設定」は、動いている版と exe の場所、常駐を始めた時刻、効いている設定（1 つずつ、既定値か変えたものか）、一時停止、自動起動の登録などを 1 ページにまとめて開きます。

exe はコンソール窓を出さない種類で作っているので、PowerShell から CLI として使うと、出力がプロンプトの後に表示されることがあります。

### 設定

トレイのメニューの「設定ファイルを開く」で、説明付きの `%APPDATA%\ShutdownLens\config.toml` が開きます（なければ作ります）。書き換えは再起動しなくても次のシャットダウンから効きます。書き方を間違えると、直すまでシャットダウンは止めず、トレイ通知で知らせます（「状態と設定」でもエラーが見られます）。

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

## 入れ方と版の上げ方

1. [Releases](https://github.com/genkis3zu/shutdown-lens/releases) から `shutdown-lens-<版>-x64.zip` を落とし、好きな場所（例：`%LOCALAPPDATA%\Programs\ShutdownLens`）に展開します
2. `shutdown-lens.exe` を起動します。初回だけ、Windows の起動時に自動で開始するか聞きます

署名していないので、初めて起動するときに「Windows によって PC が保護されました」と出ることがあります（［詳細情報］→［実行］）。ウイルス対策ソフトに止められることもあります。落とした zip が本物かは、次のどちらかで確かめられます。

```powershell
Get-FileHash shutdown-lens-0.4.2-x64.zip -Algorithm SHA256   # リリースの SHA256SUMS.txt と比べる
gh attestation verify shutdown-lens-0.4.2-x64.zip --repo genkis3zu/shutdown-lens   # GitHub Actions がこのリポジトリのソースからビルドしたことを確かめる
```

**版を上げる**：新しい exe を起動すると、動いている古い版は終了し、新しい版に入れ替わります（トレイ通知で知らせます）。古い exe が Windows の起動時に開始するよう登録されていたら、その登録も新しい exe に移します。同じ場所の exe を上書きするときは、先にトレイから「終了」してください（動いている exe は上書きできません）。今動いている版は、トレイアイコンにマウスを載せる、メニューの先頭の行、「状態と設定」、`shutdown-lens doctor` のどれでも分かります。

winget での配布は準備中です（v1.0 で申請する予定）。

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
./scripts/package.ps1   # 配布用：dist\ に zip、SHA256SUMS.txt、winget のマニフェスト
```

`v*` のタグを push すると、GitHub Actions がソースからビルドして、zip と SHA256 と Build Provenance を付けた下書きのリリースを作ります（公開は確かめてから手で行います）。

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
| `%LOCALAPPDATA%\ShutdownLens\status.html` | 「状態と設定」のページ（開いたときに作る） |
| `%APPDATA%\ShutdownLens\config.toml` | 設定（「設定ファイルを開く」を使ったときだけ） |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` の `ShutdownLens` | 自動起動（選んだときだけ） |

これらは手元で使うためのファイルで、実際のパス（ユーザー名を含む）がそのまま入っています。人に見せるときは、レポートの「フォーラムや AI に貼る用」の欄や `history` の表示を使ってください（ユーザー名を伏せてあります）。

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
- 管理者権限で動いているプロセスや別のユーザーのプロセスは、閉じてから続行で閉じられません（そのときはシャットダウンをやり直さず、知らせます）
- 閉じてから続行は、対象を確かめてから閉じるまで、また閉じてからシャットダウンをやり直すまでの、ごく短い間に状況が変わることを完全には防げません（Windows の仕組みの限界です）
- 判定の 1 秒の期限は、Windows の呼び出しそのものを途中で打ち切ることはできません。呼び出しから戻った時点で期限を過ぎていれば、止めずにシャットダウンを続けます
- 3 つ以上の版をほぼ同時に起動すると、Windows の起動時に開始する登録が古い exe に残ることがあります。「状態と設定」の自動起動の行で分かり、メニューの「Windows の起動時に開始する」で登録し直せます
- 署名していないため、SmartScreen やウイルス対策ソフトに止められることがあります。作者の PC（ノートン 360）で確かめた動きは次のとおりです。ほかの PC でも同じになるとは限りません
  - Releases から落とした exe：0.4.1 は、初めての起動で動き始めるまで 1 分ほど待たされました。0.4.2 は、公開前の確認で `--version` だけの起動も止められました（4 回中 4 回）。ノートンに誤検知として報告した後にもう一度確かめると、待たされずに起動しました（報告の効果かは分かりません）
  - 自分でビルドしたばかりの exe：引数なしで起動すると、動き始めるまで 25 秒ほど待たされました（引数ありのコマンドは待たされない）

まだないもの（予定）：署名と winget への申請、仮想マシンでの結合テストの実施（v1.0。手順は [docs/VM-TEST.md](docs/VM-TEST.md)）。その前に v0.4 のまま仕上げを続けます（v0.4.x）。詳しくは [docs/SPEC.md](docs/SPEC.md) の 10 章。

## 仕様と開発

- 仕様：[docs/SPEC.md](docs/SPEC.md)
- 開発のルール：[CLAUDE.md](CLAUDE.md)
- 仮想マシンでの結合テストの手順：[docs/VM-TEST.md](docs/VM-TEST.md)
- テストには作者の PC のイベントログ（ユーザー名・コンピューター名・SID は伏せたもの）を使っています：`tests/fixtures/`
- 脆弱性の報告：[SECURITY.md](SECURITY.md)

## ライセンス

MIT または Apache-2.0 のどちらかを選べます（[LICENSE-MIT](LICENSE-MIT)、[LICENSE-APACHE](LICENSE-APACHE)）。

---

## English

ShutdownLens is a small Windows tray app for shutdowns and restarts that get stuck or take too long.

- **Before a shutdown**, it names the processes that are likely to stall it, so you can cancel and go back to your work.
- **After a shutdown**, at the next start, it reports where the last shutdown stopped and what held it up.

It is aimed at **processes without a window** (MCP servers, Node/Python dev servers, background scripts), which never appear on the standard Windows "This app is preventing shutdown" screen.

> **Work in progress (v0.4, before the first stable release).** The zip is on [Releases](https://github.com/genkis3zu/shutdown-lens/releases) and is not signed yet. You can also [build it from source](#build-from-source).

### Promises

- No administrator rights
- No network connections and no telemetry. All data stays on your PC
- No driver and no service. Delete the exe and the data folders and it is gone
- When in doubt, it does nothing: if its check does not finish within one second, fails, or panics, the shutdown continues

### What it does

#### After a shutdown: the report

At startup it reads the Windows event log and decides how the last shutdown ended.

| Last shutdown | How it is decided |
|---|---|
| Normal | The event log stop (6006) follows the shutdown start (1074). Longer than 60 seconds counts as "slow" |
| Stuck | No 6006 after 1074, and the next start recorded an unexpected power loss (41 / 6008) |
| Lost power without a shutdown | 41 / 6008 with no 1074 (a freeze or power cut, not a shutdown problem) |

If there was a problem, a tray notification opens an HTML report. The report lists the processes that delayed the shutdown (winsrvext 100), services that did not stop, apps that stopped responding and so on, with a text version to paste into a forum or an AI chat. User names in paths are replaced with `%USERPROFILE%`.

#### Before a shutdown: the Guard

While it runs in the tray, it checks for processes that would stall a shutdown or restart just before it happens. If it finds one, it holds the shutdown with a reason on the standard Windows screen, and you choose between "Cancel" (go back) and "Shut down anyway".

It holds the shutdown only when one of these is running:

1. An interpreter (`python.exe`, `node.exe`, `uv.exe`, `java.exe`, …) with no visible window, whose exe delayed a shutdown in the last 30 days (winsrvext 100 in the event log)
2. Anything in the `include` list of the settings file
3. An exe you approved in the learned list (the tray menu asks, one at a time, about exes that keep delaying shutdowns)

Interpreters with no such record (Stream Deck plugins, for example) are not held; they are only listed by the check. It never holds a critical shutdown (`ENDSESSION_CRITICAL`), a sign-out, an installer's request to close apps, a Windows Update restart (unless you set `block_on_update_restart = true`), or a shutdown while paused or with `mode = "notify"` / `"off"`.

After you cancel, it asks whether to **close and continue**. "Yes" closes those processes (it asks a window to close first, then forces the process to exit if it is still there) and redoes the restart or shutdown.

### Install and upgrade

1. Download `shutdown-lens-<version>-x64.zip` from [Releases](https://github.com/genkis3zu/shutdown-lens/releases) and extract it anywhere (for example `%LOCALAPPDATA%\Programs\ShutdownLens`).
2. Run `shutdown-lens.exe`. The first time, it asks whether to start with Windows.

The exe is not signed yet, so SmartScreen ("Windows protected your PC" → More info → Run anyway) or antivirus software may stop it. You can check the download in either of these ways:

```powershell
Get-FileHash shutdown-lens-0.4.2-x64.zip -Algorithm SHA256   # compare with SHA256SUMS.txt in the release
gh attestation verify shutdown-lens-0.4.2-x64.zip --repo genkis3zu/shutdown-lens   # proves GitHub Actions built it from this repository
```

**Upgrading**: start the new exe. The running older version exits and the new one takes over (a tray notification says so). If the old exe was set to start with Windows, that setting moves to the new exe. To overwrite the exe in place, exit it from the tray first (a running exe cannot be overwritten). To see which version is running, hover over the tray icon, look at the first line of the tray menu, open **Status and settings**, or run `shutdown-lens doctor`.

A winget package is not available yet (planned for v1.0).

Requirements: Windows 10 22H2 or Windows 11 (x64).

### Commands

| Command | What it does |
|---|---|
| `shutdown-lens` | Stay in the tray. Notifies you if the last shutdown had a problem. The first time, asks whether to start with Windows |
| `shutdown-lens report [--open] [--out <file>]` | Show the report on the last shutdown and save the HTML |
| `shutdown-lens check` | List the processes that would hold a shutdown now and the ones being watched, with the reason for each (identical ones share a line, with a count such as `×3`) |
| `shutdown-lens history` | Show the shutdown history |
| `shutdown-lens doctor` | Show status and settings (version and location of the running tray app, settings in effect and which differ from the defaults, event log, start with Windows, fast startup) |
| `shutdown-lens --simulate [--critical\|--logoff]` | Send a shutdown query to its own window and show the decision (no real shutdown happens) |
| `shutdown-lens --uninstall` | Stop starting with Windows |
| `shutdown-lens --help` / `--version` | Show usage / the version |

Right-click the tray icon for: Status and settings / Would shutting down now be held? / Open the last report / Open the history / Suggested processes to watch (only when there are any) / Pause (next shutdown only, or for today) / Open the settings file / Start when Windows starts / Exit. The icon is blue while watching, orange when the last shutdown had a problem, and grey while paused. Hovering over it shows the version and the state.

**Status and settings** opens one page with the running version and exe location, when it started, each setting in effect (default or changed), pause, start-with-Windows and the learned list.

The exe is built for the Windows subsystem so that it never opens a console window. When you use it as a CLI from PowerShell, the output may therefore appear after the next prompt.

### Settings

**Open the settings file** in the tray menu opens `%APPDATA%\ShutdownLens\config.toml` with comments (it is created if missing). Changes apply from the next shutdown without a restart. If the file has a mistake, ShutdownLens does not hold shutdowns until it is fixed, and tells you with a tray notification (the error is also shown in **Status and settings**).

```toml
mode = "ask"                  # ask (hold) | notify (only record) | off
block_on_update_restart = false
slow_threshold_seconds = 60

[detect]
include = ['my-server.exe']                                  # always hold for these (exe name or path, * and ? allowed)
ignore = ['C:\Users\*\AppData\Roaming\Elgato\StreamDeck\*']  # never hold for these

[close]
grace_seconds = 5             # how long "close and continue" waits before forcing a process to exit
```

### Files

| Location | Contents |
|---|---|
| `%LOCALAPPDATA%\ShutdownLens\reports\` | HTML reports (one per shutdown) |
| `%LOCALAPPDATA%\ShutdownLens\logs\` | Logs (1 MB × 3 files) |
| `%LOCALAPPDATA%\ShutdownLens\history.jsonl`, `history.html` | Shutdown history |
| `%LOCALAPPDATA%\ShutdownLens\state.json` | What the Guard recorded just before a shutdown (used to estimate where it stopped) |
| `%LOCALAPPDATA%\ShutdownLens\learned.json` | Learned list (exes you chose to watch or not to watch) |
| `%LOCALAPPDATA%\ShutdownLens\pause.json` | Pause state |
| `%LOCALAPPDATA%\ShutdownLens\autostart-asked` | Marks that the start-with-Windows question was already asked |
| `%LOCALAPPDATA%\ShutdownLens\status.html` | The **Status and settings** page (written when you open it) |
| `%APPDATA%\ShutdownLens\config.toml` | Settings (only after you use **Open the settings file**) |
| `ShutdownLens` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` | Start with Windows (only if you chose it) |

These files are for your own use and contain real paths, including your user name. To show something to other people, use the paste-ready text in the report or the output of `history`; user names are hidden there.

### Removing it

1. Right-click the tray icon and choose **Exit**
2. Run `shutdown-lens --uninstall` (stops starting with Windows)
3. Delete the exe, `%LOCALAPPDATA%\ShutdownLens` and `%APPDATA%\ShutdownLens`

### Known limits

- A hang in the kernel or a driver cannot be undone; you only get the report at the next start.
- Forced shutdowns (`shutdown /f`) and critical shutdowns cannot be held.
- The standard Windows screen cannot get extra buttons; only the reason text.
- Most recorded delays are about 5 seconds each. If something else stalls the shutdown for longer, the Guard cannot prevent it.
- On PCs with fast startup enabled, the report's decision has been checked on the author's PC only.
- Holding a real shutdown, and redoing it after "close and continue", have not yet been tested in a virtual machine (procedure: [docs/VM-TEST.md](docs/VM-TEST.md)).
- Processes running as administrator or as another user cannot be closed by "close and continue" (the shutdown is then not redone, and you are told).
- "Close and continue" cannot fully rule out a change in the very short time between checking a process and closing it, or between closing and redoing the shutdown (a limit of how Windows works).
- The one-second limit cannot interrupt a Windows call that is already running. If the limit has passed when the call returns, the shutdown continues without being held.
- If three or more versions are started at almost the same time, the start-with-Windows entry can be left pointing at an old exe. **Status and settings** shows it, and **Start when Windows starts** in the menu sets it again.
- The exe is not signed, so SmartScreen or antivirus software may stop it. This is what happened on the author's PC (Norton 360); other PCs may behave differently.
  - An exe downloaded from Releases: 0.4.1 was held for about a minute the first time it was started. 0.4.2 was stopped in a check before its release, even with only `--version` (4 times out of 4). When it was checked again after being reported to Norton as a false positive, it started without being held (whether the report was the reason is not known).
  - A freshly built exe: started without arguments, it was held for about 25 seconds before it ran (commands with arguments were not).

Not there yet: code signing, the winget package and the virtual machine tests (planned for v1.0). Until then, development continues as v0.4.x.

### Build from source

You need Rust stable (`x86_64-pc-windows-msvc`), Visual Studio Build Tools (C++) and the Windows SDK.

```powershell
git clone https://github.com/genkis3zu/shutdown-lens.git
cd shutdown-lens
cargo build --release
# target\release\shutdown-lens.exe
```

For development: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `cargo deny check`. `./scripts/package.ps1` makes the zip, `SHA256SUMS.txt` and the winget manifests in `dist\`. Pushing a `v*` tag makes GitHub Actions build from source and create a draft release with the zip, the SHA-256 sums and build provenance; the draft is published by hand after checking it.

### More

- The UI is in Japanese and English, chosen from the Windows display language.
- Specification (Japanese): [docs/SPEC.md](docs/SPEC.md)
- Reporting a vulnerability: [SECURITY.md](SECURITY.md)
- License: MIT or Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE))
