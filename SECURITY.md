# セキュリティ / Security

## 脆弱性の報告

脆弱性を見つけたら、公開の Issue ではなく、GitHub の非公開の報告機能で知らせてください。

1. このリポジトリの **Security** タブを開く
2. **Report a vulnerability** を押す
3. 再現の手順、影響、わかっていれば直し方の案を書く

受け取ったら、内容を確かめて返信します。修正を公開するまでは、内容を公開しないでください。

## 対象

- `main` ブランチの最新のコードと、最新のリリース（v0.4 は正式リリース前の版で、署名はまだありません）
- 特に重要なもの
  - シャットダウンを妨げ続けてしまう不具合（「フェイルオープン」の原則に反するもの）
  - 他のプロセスの情報（コマンドライン、パス）やイベントログの内容が、レポート（HTML）や理由文を通じて悪用できるもの
  - 管理者権限を要求しない、通信しない、という約束が破れるもの

## このソフトの約束

- 管理者権限を要求しません（マニフェストは `asInvoker`）
- ネットワーク通信をしません。通信するクレートは `cargo deny` で禁止しています（`deny.toml`）
- `unsafe` は `src/sys/` の中だけで使います
- データはすべてあなたの PC の中に置きます（`%LOCALAPPDATA%\ShutdownLens` と、設定ファイルの `%APPDATA%\ShutdownLens`）

---

## Reporting a vulnerability

Please do not open a public issue. Use GitHub's private reporting instead: open the **Security** tab of this repository and choose **Report a vulnerability**. Include steps to reproduce and the impact.

Only the latest `main` branch and the latest release are supported (v0.4 is a pre-1.0 release and is not signed yet).
