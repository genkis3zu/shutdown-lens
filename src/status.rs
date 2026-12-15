//! 「状態と設定」（トレイ）と `doctor`（CLI）の中身（SPEC 4.8）。
//!
//! `collect` で OS とファイルから値を集め、`text` / `html` で表示にする。表示は純粋関数。
//! パスはすべて `%USERPROFILE%` に置き換えてから持つ。

use std::fmt::Write as _;
use std::time::Duration;

use crate::config::{self, Config, Mode};
use crate::history::{self, Learned, Pause};
use crate::i18n::{Lang, StatusLabels};
use crate::instance;
use crate::render::{Context, escape_html, mask_text};
use crate::time::{TimeZone as _, Timestamp};
use crate::{eventlog, paths, sys};

/// 常駐の様子。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resident {
    /// これ自身が常駐している（トレイの「状態と設定」）
    This {
        pid: u32,
        started_at: Option<i64>,
    },
    NotRunning,
    /// 動いているが、版の問い合わせに答えない（固まっている等）
    NoAnswer {
        pid: Option<u32>,
    },
    /// 動いている。`version` が `None` なら 0.3 以前（版を答えない）
    Running {
        version: Option<String>,
        pid: Option<u32>,
        exe: Option<String>,
        started_at: Option<i64>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigState {
    Missing,
    Read,
    /// 読めない（ユーザー名を伏せたエラー文）
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Autostart {
    Off,
    This,
    /// 別の exe（伏せたコマンド）
    Other(String),
}

/// 集めた値。
#[derive(Debug, Clone)]
pub struct Status {
    pub version: String,
    pub exe: Option<String>,
    pub resident: Resident,
    pub os: String,
    pub data_dir: Option<String>,
    pub config_path: Option<String>,
    pub config_state: ConfigState,
    /// 効いている設定（読めないときは既定値）
    pub config: Config,
    pub pause: Pause,
    /// 現地時刻の今日（`2026-12-15`）。「今日だけ」の一時停止が効いているかに使う
    pub today: String,
    pub autostart: Autostart,
    pub learned: (usize, usize),
    /// 見張りの候補の件数（常駐のときだけ分かる）
    pub proposals: Option<usize>,
    /// シャットダウンを遅らせた記録のある exe の件数（常駐のときだけ分かる）
    pub watched: Option<usize>,
    pub eventlog: Result<usize, String>,
    pub fast_startup: Option<bool>,
}

/// 設定の 1 項目（キー、値、既定値と同じか）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    pub key: &'static str,
    pub value: String,
    pub is_default: bool,
}

pub fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Ask => "ask",
        Mode::Notify => "notify",
        Mode::Off => "off",
    }
}

/// 効いている設定を、既定値と比べながら 1 つずつ並べる。
/// include / ignore などのパスに入ったユーザー名は伏せる（`profile` は `%USERPROFILE%` の値）。
pub fn settings(config: &Config, none: &str, profile: Option<&str>) -> Vec<Setting> {
    let d = Config::default();
    let list = |v: &[String]| {
        if v.is_empty() {
            none.to_string()
        } else {
            mask_text(&v.join(", "), profile)
        }
    };
    vec![
        Setting {
            key: "mode",
            value: mode_name(config.mode).into(),
            is_default: config.mode == d.mode,
        },
        Setting {
            key: "block_on_update_restart",
            value: config.block_on_update_restart.to_string(),
            is_default: config.block_on_update_restart == d.block_on_update_restart,
        },
        Setting {
            key: "slow_threshold_seconds",
            value: config.slow_threshold_seconds.to_string(),
            is_default: config.slow_threshold_seconds == d.slow_threshold_seconds,
        },
        Setting {
            key: "detect.interpreters",
            value: list(&config.detect.interpreters),
            is_default: config.detect.interpreters == d.detect.interpreters,
        },
        Setting {
            key: "detect.include",
            value: list(&config.detect.include),
            is_default: config.detect.include == d.detect.include,
        },
        Setting {
            key: "detect.ignore",
            value: list(&config.detect.ignore),
            is_default: config.detect.ignore == d.detect.ignore,
        },
        Setting {
            key: "close.grace_seconds",
            value: config.close.grace_seconds.to_string(),
            is_default: config.close.grace_seconds == d.close.grace_seconds,
        },
    ]
}

/// 表の 1 行。`warn` は目立たせる（設定が読めない等）。
struct Row {
    label: String,
    value: String,
    tag: Option<&'static str>,
    warn: bool,
}

struct Section {
    title: &'static str,
    rows: Vec<Row>,
}

fn row(label: &str, value: impl Into<String>) -> Row {
    Row {
        label: label.to_string(),
        value: value.into(),
        tag: None,
        warn: false,
    }
}

fn time_text(ctx: &Context<'_>, ms: i64) -> String {
    ctx.tz.to_local(Timestamp::from_unix_millis(ms)).to_string()
}

fn sections(s: &Status, ctx: &Context<'_>) -> Vec<Section> {
    let lang = ctx.lang;
    let l = lang.status_labels();
    let unknown = || l.unknown.to_string();

    // ShutdownLens（この exe と常駐）
    let mut app = Vec::new();
    match &s.resident {
        Resident::This { pid, started_at } => {
            app.push(row(l.resident, lang.status_running(&s.version)));
            app.push(row(l.exe, s.exe.clone().unwrap_or_else(unknown)));
            app.push(row(l.pid, pid.to_string()));
            if let Some(t) = started_at {
                app.push(row(l.started, time_text(ctx, *t)));
            }
        }
        other => {
            app.push(row(
                l.this_exe,
                format!("{} — {}", s.version, s.exe.clone().unwrap_or_else(unknown)),
            ));
            let (state, pid, exe, started) = resident_rows(other, lang, &l);
            app.push(row(l.resident, state));
            if let Some(pid) = pid {
                app.push(row(l.pid, pid.to_string()));
            }
            if let Some(exe) = exe {
                app.push(row(l.resident_exe, exe));
            }
            if let Some(t) = started {
                app.push(row(l.started, time_text(ctx, t)));
            }
        }
    }

    // 設定
    let mut set = Vec::new();
    let path = s.config_path.clone().unwrap_or_else(unknown);
    match &s.config_state {
        ConfigState::Missing => set.push(row(l.config, format!("{path} — {}", l.config_missing))),
        ConfigState::Read => set.push(row(l.config, format!("{path} — {}", l.config_ok))),
        ConfigState::Error(e) => {
            set.push(row(l.config, path));
            set.push(Row {
                label: String::new(),
                value: format!("{}\n{e}", l.config_error_note),
                tag: None,
                warn: true,
            });
        }
    }
    for st in settings(&s.config, l.none, ctx.user_profile) {
        set.push(Row {
            label: st.key.to_string(),
            value: st.value,
            tag: Some(if st.is_default {
                l.default_value
            } else {
                l.changed_value
            }),
            warn: false,
        });
    }

    // 見張りの状態
    let mut guard = Vec::new();
    let pause = if s.pause.once {
        lang.menu_pause_once().to_string()
    } else if let Some(day) = s.pause.day.as_deref().filter(|d| *d == s.today) {
        lang.status_pause_day(day)
    } else {
        l.off.to_string()
    };
    guard.push(row(l.pause, pause));
    guard.push(row(
        l.autostart,
        match &s.autostart {
            Autostart::Off => l.off.to_string(),
            Autostart::This => l.autostart_this.to_string(),
            Autostart::Other(cmd) => format!("{} — {cmd}", l.autostart_other),
        },
    ));
    guard.push(row(
        l.learned,
        lang.status_learned(s.learned.0, s.learned.1),
    ));
    if let Some(n) = s.proposals {
        guard.push(row(l.proposals, lang.status_count(n)));
    }
    if let Some(n) = s.watched {
        guard.push(row(l.watched, lang.status_count(n)));
    }

    // Windows とデータ
    let env = vec![
        row(l.os, s.os.clone()),
        row(l.lang, lang.code()),
        row(l.data, s.data_dir.clone().unwrap_or_else(unknown)),
        row(
            l.eventlog,
            match &s.eventlog {
                Ok(n) => lang.status_events(l.eventlog_ok, *n),
                Err(e) => e.clone(),
            },
        ),
        row(
            l.fast_startup,
            match s.fast_startup {
                Some(true) => l.on,
                Some(false) => l.off,
                None => l.unknown,
            },
        ),
    ];

    vec![
        Section {
            title: l.section_app,
            rows: app,
        },
        Section {
            title: l.section_settings,
            rows: set,
        },
        Section {
            title: l.section_guard,
            rows: guard,
        },
        Section {
            title: l.section_env,
            rows: env,
        },
    ]
}

/// 常駐の様子（状態の文、PID、exe、開始時刻）。
fn resident_rows(
    r: &Resident,
    lang: Lang,
    l: &StatusLabels,
) -> (String, Option<u32>, Option<String>, Option<i64>) {
    match r {
        Resident::This { pid, started_at } => {
            (l.resident_this.to_string(), Some(*pid), None, *started_at)
        }
        Resident::NotRunning => (l.resident_none.to_string(), None, None, None),
        Resident::NoAnswer { pid } => (l.resident_no_answer.to_string(), *pid, None, None),
        Resident::Running {
            version,
            pid,
            exe,
            started_at,
        } => (
            version
                .as_deref()
                .map_or_else(|| l.resident_old.to_string(), |v| lang.status_running(v)),
            *pid,
            exe.clone(),
            *started_at,
        ),
    }
}

/// `doctor` の表示。
pub fn text(s: &Status, ctx: &Context<'_>) -> String {
    let mut out = String::new();
    for sec in sections(s, ctx) {
        let _ = writeln!(out, "[{}]", sec.title);
        for r in sec.rows {
            let value = r.value.replace('\n', " — ");
            let tag = r.tag.map(|t| format!("（{t}）")).unwrap_or_default();
            if r.label.is_empty() {
                let _ = writeln!(out, "  ! {value}");
            } else {
                let _ = writeln!(out, "  {}: {value}{tag}", r.label);
            }
        }
    }
    out
}

/// 「状態と設定」の HTML（1 ファイルで完結し、外部のものを読まない）。
pub fn html(s: &Status, ctx: &Context<'_>) -> String {
    let lang = ctx.lang;
    let l = lang.status_labels();
    let e = escape_html;
    let mut h = String::new();
    let _ = write!(
        h,
        "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{} — ShutdownLens {}</title>\n<style>{}\n.tag {{ display: inline-block; margin-left: 8px; padding: 0 8px; border-radius: 10px; font-size: 12px; border: 1px solid var(--line); color: var(--muted); }}\n.tag.changed {{ color: var(--warn); border-color: var(--warn); }}\n.warnbox {{ border-left: 4px solid var(--bad); padding: 6px 12px; background: var(--card); }}\n.warnbox pre {{ margin: 6px 0 0; font: 12.5px/1.5 Consolas, \"Cascadia Mono\", monospace; white-space: pre-wrap; word-break: break-all; }}\n</style>\n</head>\n<body>\n<main>\n<p class=\"app\">ShutdownLens {}</p>\n<h1 class=\"ok\">{}</h1>\n<p class=\"note\">{}</p>\n",
        lang.code(),
        e(l.title),
        e(&s.version),
        crate::render::STYLE,
        e(&s.version),
        e(l.title),
        e(l.page_note),
    );
    for sec in sections(s, ctx) {
        let _ = writeln!(h, "<h2>{}</h2>\n<dl>", e(sec.title));
        for r in sec.rows {
            if r.warn {
                // 1 行目が説明、2 行目からがエラー文（TOML の ^ の位置がずれないよう等幅で出す）
                let (note, detail) = r.value.split_once('\n').unwrap_or((&r.value, ""));
                let _ = writeln!(
                    h,
                    "<dt></dt><dd><div class=\"warnbox\">{}<pre>{}</pre></div></dd>",
                    e(note),
                    e(detail)
                );
                continue;
            }
            let tag = match r.tag {
                Some(t) if t == l.changed_value => {
                    format!("<span class=\"tag changed\">{}</span>", e(t))
                }
                Some(t) => format!("<span class=\"tag\">{}</span>", e(t)),
                None => String::new(),
            };
            let _ = writeln!(
                h,
                "<dt>{}</dt><dd><code>{}</code>{tag}</dd>",
                e(&r.label),
                e(&r.value)
            );
        }
        h.push_str("</dl>\n");
    }
    let _ = write!(
        h,
        "<footer>ShutdownLens {} — {}</footer>\n</main>\n</body>\n</html>\n",
        e(&s.version),
        e(lang.texts().privacy_footer)
    );
    h
}

// ---- 値を集める（OS とファイルを読む） ----

/// 常駐しているウィンドウを探すための名前（SPEC 4.8）。
#[derive(Debug, Clone, Copy)]
pub struct ResidentWindow<'a> {
    pub class: &'a str,
    pub title: &'a str,
}

/// 動いている常駐に問い合わせる（`doctor` 用）。
pub fn query_resident(w: ResidentWindow<'_>, profile: Option<&str>) -> Resident {
    let Some(r) = sys::instance::find(w.class, w.title) else {
        return Resident::NotRunning;
    };
    let pid = r.pid();
    let Some(answer) = r.version(Duration::from_secs(2)) else {
        return Resident::NoAnswer { pid };
    };
    // 0 は答えない（0.3 以前）。印のない数は ShutdownLens の答えとはみなさない
    let version = match answer {
        0 => None,
        n => match instance::version_text(n) {
            Some(v) => Some(v),
            None => return Resident::NoAnswer { pid },
        },
    };
    let exe = pid
        .and_then(sys::process::exe_path)
        .map(|p| mask_text(&p, profile));
    // 常駐が書いた状態ファイルの開始時刻（0.4 以降の常駐だけ。古い常駐の記録は当てにならない）
    let started_at = version.as_ref().and_then(|_| {
        paths::state_file()
            .as_deref()
            .and_then(history::read_json::<history::GuardState>)
            .map(|s| s.started_at)
            .filter(|t| *t > 0)
    });
    Resident::Running {
        version,
        pid,
        exe,
        started_at,
    }
}

/// 常駐だけが知っている値。
#[derive(Debug, Clone, Copy, Default)]
pub struct Known {
    pub proposals: Option<usize>,
    pub watched: Option<usize>,
}

/// OS とファイルから値を集める（時間がかかりうるので、常駐では別スレッドで呼ぶ）。
pub fn collect(version: &str, resident: Resident, known: Known) -> Status {
    let profile = paths::user_profile();
    let mask = |p: &std::path::Path| mask_text(&p.display().to_string(), profile.as_deref());

    const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = sys::reg::hklm_string(NT, "CurrentBuild").unwrap_or_default();
    let name = match build.parse::<u32>() {
        Ok(b) if b >= 22_000 => "Windows 11",
        Ok(_) => "Windows 10",
        Err(_) => "Windows",
    };
    let display = sys::reg::hklm_string(NT, "DisplayVersion").unwrap_or_default();

    let config_path = paths::config_file();
    let loaded = config::load(config_path.as_deref());
    let config_state = match (&config_path, &loaded.error) {
        (_, Some(e)) => ConfigState::Error(mask_text(e, profile.as_deref())),
        (Some(p), None) if p.exists() => ConfigState::Read,
        _ => ConfigState::Missing,
    };

    let exe = std::env::current_exe().ok();
    let autostart = match sys::autostart::get() {
        None => Autostart::Off,
        Some(cmd) => {
            let ours = exe.as_ref().map(|p| format!("\"{}\"", p.display()));
            if ours.is_some_and(|o| same_command(&cmd, &o)) {
                Autostart::This
            } else {
                Autostart::Other(mask_text(&cmd, profile.as_deref()))
            }
        }
    };
    let pause: Pause = paths::pause_file()
        .as_deref()
        .and_then(history::read_json)
        .unwrap_or_default();
    let learned: Learned = paths::learned_file()
        .as_deref()
        .and_then(history::read_json)
        .unwrap_or_default();
    let hiberboot = sys::reg::hklm_dword(
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Power",
        "HiberbootEnabled",
    );

    Status {
        version: version.to_string(),
        exe: exe.as_deref().map(mask),
        resident,
        os: format!("{name} {display} (build {build})"),
        data_dir: paths::data_dir().as_deref().map(mask),
        config_path: config_path.as_deref().map(mask),
        config_state,
        config: loaded.config,
        pause,
        today: sys::tz::SystemTimeZone.to_local(Timestamp::now()).date(),
        autostart,
        learned: (learned.approved.len(), learned.rejected.len()),
        proposals: known.proposals,
        watched: known.watched,
        eventlog: eventlog::read_recent(eventlog::DEFAULT_DAYS)
            .map(|ev| ev.len())
            .map_err(|e| mask_text(&e.to_string(), profile.as_deref())),
        fast_startup: hiberboot.map(|v| v == 1),
    }
}

/// Run キーの値が同じ exe を指しているか（引用符と大文字小文字の違いは無視）。
pub fn same_command(registered: &str, ours: &str) -> bool {
    let norm = |s: &str| s.trim().trim_matches('"').to_lowercase();
    norm(registered) == norm(ours)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::FixedOffset;

    fn status(resident: Resident) -> Status {
        Status {
            version: "0.4.0".into(),
            exe: Some(r"%USERPROFILE%\bin\shutdown-lens.exe".into()),
            resident,
            os: "Windows 11 25H2 (build 26200)".into(),
            data_dir: Some(r"%USERPROFILE%\AppData\Local\ShutdownLens".into()),
            config_path: Some(r"%USERPROFILE%\AppData\Roaming\ShutdownLens\config.toml".into()),
            config_state: ConfigState::Read,
            config: Config::default(),
            pause: Pause::default(),
            today: "2026-12-15".into(),
            autostart: Autostart::This,
            learned: (1, 2),
            proposals: Some(3),
            watched: Some(4),
            eventlog: Ok(120),
            fast_startup: Some(false),
        }
    }

    fn ctx<'a>(lang: Lang, tz: &'a FixedOffset) -> Context<'a> {
        Context {
            lang,
            tz,
            user_profile: None,
            version: "0.4.0",
        }
    }

    #[test]
    fn settings_mark_changed_values() {
        let mut c = Config::default();
        assert!(settings(&c, "-", None).iter().all(|s| s.is_default));
        c.mode = Mode::Notify;
        c.detect.include = vec!["node.exe".into()];
        c.close.grace_seconds = 10;
        let rows = settings(&c, "-", None);
        let changed: Vec<_> = rows
            .iter()
            .filter(|s| !s.is_default)
            .map(|s| (s.key, s.value.as_str()))
            .collect();
        assert_eq!(
            changed,
            vec![
                ("mode", "notify"),
                ("detect.include", "node.exe"),
                ("close.grace_seconds", "10"),
            ]
        );
        let ignore = rows.iter().find(|s| s.key == "detect.ignore").unwrap();
        assert_eq!(ignore.value, "-");
    }

    #[test]
    fn settings_mask_user_names_in_paths() {
        let mut c = Config::default();
        c.detect.include = vec![r"C:\Users\taro\tools\server.exe".into()];
        c.detect.ignore = vec![r"C:\Users\hanako\x\*".into()];
        let rows = settings(&c, "-", Some(r"C:\Users\taro"));
        let value = |k| rows.iter().find(|s| s.key == k).unwrap().value.clone();
        assert_eq!(value("detect.include"), r"%USERPROFILE%\tools\server.exe");
        assert_eq!(value("detect.ignore"), r"C:\Users\<user>\x\*");

        // 表示（文字・HTML）にも本名が出ない
        let tz = FixedOffset(0);
        let mut s = status(Resident::NotRunning);
        s.config = c;
        let c = Context {
            lang: Lang::Ja,
            tz: &tz,
            user_profile: Some(r"C:\Users\taro"),
            version: "0.4.0",
        };
        for out in [text(&s, &c), html(&s, &c)] {
            assert!(!out.contains("taro") && !out.contains("hanako"), "{out}");
        }
    }

    #[test]
    fn text_shows_this_resident_with_start_time() {
        let tz = FixedOffset(9 * 60);
        // 2026-12-15T00:00:00Z = 09:00 JST
        let s = status(Resident::This {
            pid: 1234,
            started_at: Some(
                Timestamp::parse_iso8601("2026-12-15T00:00:00Z")
                    .unwrap()
                    .unix_millis(),
            ),
        });
        let t = text(&s, &ctx(Lang::Ja, &tz));
        assert!(t.contains("動いている（0.4.0）"), "{t}");
        assert!(t.contains("PID: 1234"), "{t}");
        assert!(t.contains("2026-12-15 09:00"), "{t}");
        assert!(t.contains("mode: ask（既定）"), "{t}");
        assert!(t.contains("承認 1 件、却下 2 件"), "{t}");
    }

    #[test]
    fn text_tells_old_or_missing_resident() {
        let tz = FixedOffset(0);
        let old = status(Resident::Running {
            version: None,
            pid: Some(77),
            exe: Some(r"D:\old\shutdown-lens.exe".into()),
            started_at: None,
        });
        let t = text(&old, &ctx(Lang::Ja, &tz));
        assert!(t.contains("この exe: 0.4.0"), "{t}");
        assert!(t.contains("0.3 以前"), "{t}");
        assert!(t.contains(r"D:\old\shutdown-lens.exe"), "{t}");

        let none = text(&status(Resident::NotRunning), &ctx(Lang::En, &tz));
        assert!(none.contains("not running"), "{none}");
    }

    #[test]
    fn config_error_is_shown_as_warning() {
        let tz = FixedOffset(0);
        let mut s = status(Resident::NotRunning);
        s.config_state = ConfigState::Error("unknown field `mod`".into());
        let t = text(&s, &ctx(Lang::Ja, &tz));
        assert!(t.contains("! 読めないため"), "{t}");
        assert!(t.contains("unknown field `mod`"), "{t}");
        let h = html(&s, &ctx(Lang::Ja, &tz));
        assert!(h.contains("class=\"warnbox\""), "{h}");
        assert!(h.contains("unknown field `mod`"), "{h}");
    }

    #[test]
    fn pause_today_only_counts_for_today() {
        let tz = FixedOffset(0);
        let mut s = status(Resident::NotRunning);
        s.pause.day = Some("2026-12-14".into());
        assert!(text(&s, &ctx(Lang::Ja, &tz)).contains("一時停止: なし"));
        s.pause.day = Some("2026-12-15".into());
        assert!(text(&s, &ctx(Lang::Ja, &tz)).contains("今日だけ（2026-12-15 の終わりまで）"));
    }

    #[test]
    fn html_escapes_values_and_marks_changed() {
        let tz = FixedOffset(0);
        let mut s = status(Resident::NotRunning);
        s.config.detect.ignore = vec!["<script>.exe".into()];
        let h = html(&s, &ctx(Lang::En, &tz));
        assert!(!h.contains("<script>.exe"));
        assert!(h.contains("&lt;script&gt;.exe"));
        assert!(h.contains("<span class=\"tag changed\">changed</span>"));
        assert!(!h.contains("http"), "外部のものを読まない");
    }

    #[test]
    fn same_command_ignores_quotes_and_case() {
        assert!(same_command(
            r#""C:\Tools\shutdown-lens.exe""#,
            r#""c:\tools\Shutdown-Lens.exe""#
        ));
        assert!(same_command(
            r"C:\Tools\shutdown-lens.exe",
            r#""C:\Tools\shutdown-lens.exe""#
        ));
        assert!(!same_command(
            r#""D:\old\shutdown-lens.exe""#,
            r#""C:\Tools\shutdown-lens.exe""#
        ));
    }
}
