//! 作者の PC のイベントログ（tests/fixtures）で判定を確かめる。

use shutdown_lens::event::parse_events;
use shutdown_lens::report::{Options, Outcome, Report, ShutdownKind, analyze, file_name};
use shutdown_lens::time::{FixedOffset, TimeZone, Timestamp};

const JST: FixedOffset = FixedOffset(9 * 60);

fn load(name: &str) -> Report {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let xml = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let events = parse_events(&xml).unwrap_or_else(|e| panic!("{path}: {e}"));
    analyze(&events, &Options::default())
}

fn jst(t: Timestamp) -> String {
    JST.to_local(t).to_string()
}

#[test]
fn stuck_2026_12_15() {
    let r = load("2026-12-15-stuck.xml");

    let start = r.start.as_ref().expect("1074");
    assert_eq!(jst(start.time), "2026-12-15 13:19:51");
    assert_eq!(start.kind, ShutdownKind::Restart);
    assert_eq!(file_name(&start.initiator), "StartMenuExperienceHost.exe");
    assert!(!start.by_windows_update);
    assert_eq!(start.attempts, 1);

    match r.outcome {
        Outcome::Stuck {
            stuck_secs,
            forced_off_at,
        } => {
            // 電源ボタン 13:30:33 まで約 10 分 42 秒
            assert_eq!(
                jst(forced_off_at.expect("PowerButtonTimestamp")),
                "2026-12-15 13:30:33"
            );
            assert_eq!(stuck_secs, 641);
        }
        other => panic!("止まった判定になっていない: {other:?}"),
    }
    assert!(r.needs_attention());
    assert_eq!(r.end_at, None);
    assert_eq!(jst(r.boot_at.unwrap()), "2026-12-15 13:31:17");

    // 前日（12-14）のシャットダウンで遅れた StabilityMatrix / steamwebhelper は含めない
    assert_eq!(r.delays.len(), 1);
    assert_eq!(file_name(&r.delays[0].path), "python.exe");
    assert!(r.delays[0].path.contains("\\uv\\cache\\"));
    assert_eq!(r.delays[0].total_ms, 5000);

    assert_eq!(r.com_timeouts.len(), 1);
    assert_eq!(jst(r.com_timeouts[0].first_at), "2026-12-15 13:23:16");

    // 起動中の Application 1002 は別の発行元（Application Hang ではない）
    assert!(r.hangs.is_empty());
}

#[test]
fn slow_2026_12_08() {
    let r = load("2026-12-08-slow.xml");
    let start = r.start.as_ref().expect("1074");
    assert_eq!(jst(start.time), "2026-12-08 23:23:31");
    // 日本語版 Windows の電源オフは「電源を切る」と記録される
    assert_eq!(start.kind, ShutdownKind::PowerOff);
    assert_eq!(r.outcome, Outcome::Slow { duration_secs: 206 });
    assert!(r.needs_attention());

    // 昼の再起動（13:30）の 10010 は含めない
    assert_eq!(r.delays.len(), 1);
    let steam = &r.delays[0];
    assert_eq!(file_name(&steam.path), "steamwebhelper.exe");
    assert_eq!(steam.count, 5);
    assert_eq!(steam.total_ms, 25_000);
    assert!(r.com_timeouts.iter().map(|c| c.count).sum::<u32>() >= 10);
}

#[test]
fn freeze_2026_11_28() {
    let r = load("2026-11-28-freeze.xml");
    assert_eq!(r.outcome, Outcome::Crashed);
    assert!(r.start.is_none());
    assert!(r.needs_attention());
    assert_eq!(jst(r.boot_at.unwrap()), "2026-11-28 22:02:52");
    assert!(r.delays.is_empty());
}

#[test]
fn normal_day() {
    let r = load("normal.xml");
    assert_eq!(
        r.outcome,
        Outcome::Normal {
            duration_secs: Some(31)
        }
    );
    assert!(!r.needs_attention());
    let start = r.start.as_ref().expect("1074");
    assert_eq!(jst(start.time), "2026-12-13 22:54:52");

    assert_eq!(r.delays.len(), 1);
    assert_eq!(file_name(&r.delays[0].path), "StabilityMatrix.exe");

    let services: Vec<(u32, &str)> = r
        .services
        .iter()
        .map(|s| (s.event_id, s.service.as_str()))
        .collect();
    assert_eq!(
        services,
        [
            (7009, "BcastDVRUserService_87ea9"),
            (7043, "Energy Server Service queencreek")
        ]
    );
}

#[test]
fn key_time_is_stable_per_shutdown() {
    let r = load("2026-12-15-stuck.xml");
    assert_eq!(
        JST.to_local(r.key_time().unwrap()).file_stamp(),
        "20261215-131951"
    );
    let r = load("2026-11-28-freeze.xml");
    assert_eq!(
        JST.to_local(r.key_time().unwrap()).file_stamp(),
        "20261128-220252"
    );
}
