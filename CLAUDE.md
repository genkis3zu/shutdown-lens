# CLAUDE.md — ShutdownLens 開発ルール

Windows のシャットダウンが止まる原因を、止まる前に名前で知らせ、止まった後にレポートする常駐アプリ。
仕様は `docs/SPEC.md`。迷ったら仕様書を優先し、仕様を変えるときは先に SPEC.md を更新する。

## 最重要原則

1. **フェイルオープン**：どんなエラー・panic・時間切れでも、シャットダウンを妨げない。`WM_QUERYENDSESSION` の処理は 1 秒で打ち切って `TRUE` を返す
2. **通信しない**：ネットワークを使うクレートを追加しない（`deny.toml` で禁止）
3. **管理者権限を要求しない**：マニフェストは `asInvoker`
4. **テストで本物のシャットダウンをしない**：開発機でシャットダウンを発生させるコードを実行しない。Guard の結合テストは VM で行う。`--simulate` で `WM_QUERYENDSESSION` 相当を自分のウィンドウに送って確かめる

## 環境

- Windows 11 Pro、MSVC Build Tools 2019 あり
- Rust stable（1.100.1、x86_64-pc-windows-msvc）、clippy・rustfmt・cargo-deny 導入済み（2026-12-15）。Git Bash から使うときは `export PATH="$HOME/.cargo/bin:$PATH"`
- `~/.cargo/config.toml` の `build.build-dir` で、ビルド途中の生成物（`build_script_build.exe` など）を `D:\Dev\.cargo-build` に置いている。Norton の誤検知対策（SPEC 8.1）。完成品は `target\` に出る
- 作業フォルダー：`D:\Dev\shutdown-lens`

## コマンド

```powershell
cargo build --release
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
cargo deny check
./scripts/package.ps1      # 配布用の zip・SHA256SUMS.txt・winget マニフェストを dist\ に作る
```

## コーディング規約

- `unsafe` は `src/sys/` の中だけ。各 `unsafe` ブロックに `// SAFETY:` コメントを書く。`#![deny(unsafe_op_in_unsafe_fn)]`
- 判定ロジック（`report.rs`、`detect.rs`）は OS に触らない純粋関数にし、単体テストを書く
- エラーは `thiserror`（ライブラリ部分）／`anyhow`（main と CLI）
- ログは `tracing`。出力先は `%LOCALAPPDATA%\ShutdownLens\logs\`（1MB × 3 世代）
- ユーザーに見せる文言は `i18n.rs` に集約（日本語・英語）
- ユーザー名を含むパスはレポートに出すとき `%USERPROFILE%` に置き換える

## テスト用データ

- `tests/fixtures/` に実機のイベントログを XML で置く（`wevtutil qe System /q:"..." /f:xml` で書き出す）
  - `2026-12-15-stuck.xml`：再起動が完了せず強制電源断（winsrvext 100 の python.exe、DCOM 10010）
  - `2026-12-08-slow.xml`：206 秒かかった（steamwebhelper）
  - `2026-11-28-freeze.xml`：シャットダウン操作なしの Kernel-Power 41
  - `normal.xml`：正常な日
- 書き出すときはユーザー名を伏せる

## 進め方

- マイルストーン順（SPEC.md 10 章）。v0.1 は Report だけ作り、シャットダウンには触れない
- 各マイルストーンの終わりに `cargo build --release` した exe を作者の PC で手動確認する
- コミットは小さく。メッセージは日本語可