//! 閉じてから続行の「プロセスを閉じる」を、テストが自分で起動した ping.exe で確かめる。
//! （シャットダウンのやり直しは、本物のシャットダウンになるのでここでは試さない）

use std::process::{Command, Stdio};
use std::time::Duration;

use shutdown_lens::sys::power::{CloseResult, close_process, process_creation_time};

fn ping_path() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{root}\System32\PING.EXE")
}

#[test]
fn closes_only_the_expected_process() {
    let mut child = Command::new(ping_path())
        .args(["-n", "60", "127.0.0.1"])
        .stdout(Stdio::null())
        .spawn()
        .expect("ping を起動できない");
    let pid = child.id();
    let created = process_creation_time(pid).expect("起動時刻を取れない");
    let grace = Duration::from_millis(200);

    // パスが違えば別のプロセスとみなして触らない
    assert_eq!(
        close_process(pid, r"C:\nowhere\other.exe", Some(created), grace),
        CloseResult::AlreadyGone
    );
    // 起動時刻が違っても触らない（PID の使い回し）
    assert_eq!(
        close_process(pid, &ping_path(), Some(created + 1), grace),
        CloseResult::AlreadyGone
    );
    // 起動時刻が分からなければ、確かめられないので閉じない
    assert!(matches!(
        close_process(pid, &ping_path(), None, grace),
        CloseResult::Failed(_)
    ));
    assert!(
        child.try_wait().unwrap().is_none(),
        "閉じてはいけないのに終わった"
    );

    // 一致すれば閉じる（ウィンドウがないのですぐ強制終了）
    assert_eq!(
        close_process(pid, &ping_path(), Some(created), grace),
        CloseResult::Closed
    );
    let status = child.wait().unwrap();
    assert!(!status.success());

    // もう終わっている
    assert_eq!(
        close_process(pid, &ping_path(), Some(created), grace),
        CloseResult::AlreadyGone
    );
}
