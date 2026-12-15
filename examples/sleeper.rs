//! VM での結合テスト用（docs/VM-TEST.md）：ウィンドウを持たず、終わらずに動き続けるだけのプロセス。
//!
//! 設定の `detect.include` に `sleeper.exe` を書くと、Guard はこれを「止める」段の候補にする。
//! 引数は動き続ける秒数（既定は 1 時間）。
//!
//! ```text
//! cargo build --release --example sleeper
//! target\release\examples\sleeper.exe 3600
//! ```

#![windows_subsystem = "windows"]

fn main() {
    let secs = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(3600);
    std::thread::sleep(std::time::Duration::from_secs(secs));
}
