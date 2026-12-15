//! 判定結果（`Report`）を、通知文・テキスト・HTML にする。OS には触らない。

use std::fmt::Write as _;

use crate::detect::{Candidate, Level};
use crate::i18n::Lang;
use crate::report::{Outcome, Report, file_name};
use crate::time::{TimeZone, Timestamp};

/// 表示に必要な環境。本番は OS から、テストは固定値で作る。
pub struct Context<'a> {
    pub lang: Lang,
    pub tz: &'a dyn TimeZone,
    /// `%USERPROFILE%` の実際の値。パス中のこれを `%USERPROFILE%` に置き換える
    pub user_profile: Option<&'a str>,
    pub version: &'a str,
}

/// パスが `profile` で始まっていたら、その部分を `%USERPROFILE%` に置き換える（大文字小文字は区別しない）。
pub fn mask_user_profile(path: &str, profile: Option<&str>) -> String {
    let Some(profile) = profile.map(|p| p.trim_end_matches(['\\', '/'])) else {
        return path.to_string();
    };
    if profile.is_empty() {
        return path.to_string();
    }
    match path.get(..profile.len()) {
        Some(head) if head.eq_ignore_ascii_case(profile) => {
            let rest = &path[profile.len()..];
            if rest.is_empty() || rest.starts_with(['\\', '/']) {
                format!("%USERPROFILE%{rest}")
            } else {
                path.to_string()
            }
        }
        _ => path.to_string(),
    }
}

/// パスから分かる補足。
fn hints(path: &str, lang: Lang) -> Vec<&'static str> {
    let t = lang.texts();
    let lower = path.to_ascii_lowercase();
    let mut out = Vec::new();
    if lower.contains("\\uv\\cache\\") || lower.contains("\\uv\\tools\\") {
        out.push(t.hint_uv_tool);
    }
    if crate::detect::DEFAULT_INTERPRETERS
        .iter()
        .any(|i| file_name(path).eq_ignore_ascii_case(i))
    {
        out.push(t.hint_interpreter);
    }
    out
}

fn kind_label(report: &Report, lang: Lang) -> String {
    match &report.start {
        Some(s) => lang.kind(&s.kind),
        None => lang.kind(&crate::report::ShutdownKind::PowerOff),
    }
}

/// 1 行の見出し。
pub fn headline(report: &Report, ctx: &Context<'_>) -> String {
    let lang = ctx.lang;
    match &report.outcome {
        Outcome::Normal { duration_secs } => {
            let d = duration_secs.map(|s| lang.duration(s));
            lang.headline_normal(d.as_deref())
        }
        Outcome::Slow { duration_secs } => {
            lang.headline_slow(&kind_label(report, lang), &lang.duration(*duration_secs))
        }
        Outcome::Stuck { .. } => lang.headline_stuck(&kind_label(report, lang)),
        Outcome::Crashed => lang.headline_crashed().to_string(),
        Outcome::Unknown(reason) => lang.headline_unknown(*reason).to_string(),
    }
}

/// 見出しの下に出す説明。
fn explanation(report: &Report, ctx: &Context<'_>) -> Vec<String> {
    let lang = ctx.lang;
    let t = lang.texts();
    match &report.outcome {
        Outcome::Stuck {
            stuck_secs,
            forced_off_at,
        } => {
            let mut v =
                vec![lang.stuck_detail(&lang.duration(*stuck_secs), forced_off_at.is_some())];
            if !report.delays.is_empty() {
                v.push(t.stuck_note.to_string());
            }
            v
        }
        Outcome::Slow { .. } if !report.delays.is_empty() => vec![t.slow_note.to_string()],
        Outcome::Crashed => vec![t.crashed_note.to_string()],
        _ => Vec::new(),
    }
}

/// 原因の候補の短い名前（「python.exe ほか 1 件」）。候補がなければ `None`。
pub fn cause_summary(report: &Report, lang: Lang) -> Option<String> {
    let first = report.delays.first()?;
    Some(lang.and_more(file_name(&first.path), report.delays.len() - 1))
}

/// トレイ通知のタイトルと本文。
pub fn notification(report: &Report, ctx: &Context<'_>) -> (String, String) {
    let lang = ctx.lang;
    let mut body = String::new();
    if let Some(c) = cause_summary(report, lang) {
        body.push_str(&lang.likely_cause(&c));
        body.push('\n');
    }
    body.push_str(lang.texts().notify_open_hint);
    (headline(report, ctx), body)
}

fn time(ctx: &Context<'_>, t: Timestamp) -> String {
    ctx.tz.to_local(t).to_string()
}

fn hms(ctx: &Context<'_>, t: Timestamp) -> String {
    ctx.tz.to_local(t).hms()
}

fn service_desc(event_id: u32, lang: Lang) -> &'static str {
    let t = lang.texts();
    match event_id {
        7043 => t.service_7043,
        7011 => t.service_7011,
        _ => t.service_7009,
    }
}

/// 詳細欄の (見出し, 値)。
fn details(report: &Report, ctx: &Context<'_>) -> Vec<(&'static str, String)> {
    let lang = ctx.lang;
    let t = lang.texts();
    let mut rows = Vec::new();
    if let Some(s) = &report.start {
        rows.push((
            t.label_started,
            format!("{}（{}）", time(ctx, s.time), lang.kind(&s.kind)),
        ));
        rows.push((
            t.label_initiator,
            mask_user_profile(&s.initiator, ctx.user_profile),
        ));
        if !s.reason.is_empty() {
            rows.push((t.label_reason, s.reason.clone()));
        }
        if s.attempts > 1 {
            rows.push((t.label_attempts, lang.times(s.attempts)));
        }
        if s.by_windows_update {
            rows.push((t.label_windows_update, String::new()));
        }
    }
    if let Some(end) = report.end_at {
        rows.push((t.label_finished, time(ctx, end)));
    }
    if let Outcome::Stuck {
        forced_off_at: Some(f),
        ..
    } = report.outcome
    {
        rows.push((t.label_forced_off, time(ctx, f)));
    }
    if let Some(b) = report.boot_at {
        rows.push((t.label_next_boot, time(ctx, b)));
    }
    rows
}

/// フォーラムや AI に貼る用のテキスト。
pub fn text(report: &Report, ctx: &Context<'_>) -> String {
    let lang = ctx.lang;
    let t = lang.texts();
    let mut out = String::new();
    let _ = writeln!(out, "{} (v{})", t.report_title, ctx.version);
    let _ = writeln!(out, "{}", headline(report, ctx));
    for line in explanation(report, ctx) {
        let _ = writeln!(out, "{line}");
    }
    out.push('\n');
    for (label, value) in details(report, ctx) {
        if value.is_empty() {
            let _ = writeln!(out, "- {label}");
        } else {
            let _ = writeln!(out, "- {label}: {value}");
        }
    }

    if !report.delays.is_empty() {
        let _ = writeln!(out, "\n## {} (winsrvext 100)", t.section_delays);
        for d in &report.delays {
            let _ = writeln!(
                out,
                "- {} — {} ({})\n  {}",
                file_name(&d.path),
                lang.delay_line(d.count, d.total_ms),
                hms(ctx, d.first_at),
                mask_user_profile(&d.path, ctx.user_profile)
            );
        }
    }
    if !report.services.is_empty() {
        let _ = writeln!(out, "\n## {} (Service Control Manager)", t.section_services);
        for s in &report.services {
            let _ = writeln!(
                out,
                "- {} — {} ({}, {})",
                s.service,
                service_desc(s.event_id, lang),
                s.event_id,
                hms(ctx, s.at)
            );
        }
    }
    if !report.hangs.is_empty() {
        let _ = writeln!(out, "\n## {} (Application Hang 1002)", t.section_hangs);
        for h in &report.hangs {
            let _ = writeln!(
                out,
                "- {} ({})\n  {}",
                h.app,
                hms(ctx, h.at),
                mask_user_profile(&h.path, ctx.user_profile)
            );
        }
    }
    if !report.popups.is_empty() {
        let _ = writeln!(out, "\n## {} (Application Popup 26)", t.section_popups);
        for p in &report.popups {
            let _ = writeln!(out, "- {}: {} ({})", p.caption, p.message, hms(ctx, p.at));
        }
    }
    if !report.com_timeouts.is_empty() {
        let _ = writeln!(out, "\n## {} (DistributedCOM 10010)", t.section_com);
        for c in &report.com_timeouts {
            let _ = writeln!(
                out,
                "- {} — {} ({})",
                c.server,
                lang.times(c.count),
                hms(ctx, c.first_at)
            );
        }
    }
    out
}

/// HTML の特殊文字をエスケープする。
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn status_class(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Normal { .. } => "ok",
        Outcome::Slow { .. } => "warn",
        Outcome::Stuck { .. } | Outcome::Crashed => "bad",
        Outcome::Unknown(_) => "unknown",
    }
}

const STYLE: &str = r#"
:root { color-scheme: light dark; --fg: #1f2328; --muted: #59636e; --bg: #ffffff; --card: #f6f8fa; --line: #d1d9e0;
  --ok: #1a7f37; --warn: #9a6700; --bad: #cf222e; --unknown: #59636e; }
@media (prefers-color-scheme: dark) { :root { --fg: #e6edf3; --muted: #9198a1; --bg: #0d1117; --card: #151b23; --line: #3d444d;
  --ok: #3fb950; --warn: #d29922; --bad: #f85149; --unknown: #9198a1; } }
* { box-sizing: border-box; }
body { margin: 0; background: var(--bg); color: var(--fg);
  font: 15px/1.7 "Segoe UI", "Yu Gothic UI", "Meiryo", system-ui, sans-serif; }
main { max-width: 780px; margin: 0 auto; padding: 32px 20px 48px; }
.app { margin: 0; color: var(--muted); font-size: 13px; letter-spacing: .04em; }
h1 { margin: 4px 0 12px; font-size: 24px; line-height: 1.4; padding-left: 12px; border-left: 6px solid var(--unknown); }
h1.ok { border-color: var(--ok); } h1.warn { border-color: var(--warn); } h1.bad { border-color: var(--bad); }
h2 { font-size: 17px; margin: 32px 0 8px; padding-bottom: 4px; border-bottom: 1px solid var(--line); }
.note { color: var(--muted); font-size: 13px; margin: 4px 0 8px; }
ul.items { list-style: none; padding: 0; margin: 0; }
ul.items li { background: var(--card); border: 1px solid var(--line); border-radius: 6px; padding: 10px 14px; margin: 8px 0; }
.name { font-weight: 600; } .meta { color: var(--muted); font-size: 13px; margin-left: 8px; }
code { font: 12.5px/1.5 Consolas, "Cascadia Mono", monospace; word-break: break-all; color: var(--muted); }
.hint { display: block; font-size: 13px; margin-top: 2px; }
dl { display: grid; grid-template-columns: max-content 1fr; gap: 4px 16px; margin: 0; }
dt { color: var(--muted); } dd { margin: 0; word-break: break-all; }
textarea { width: 100%; min-height: 180px; font: 12.5px/1.5 Consolas, "Cascadia Mono", monospace; background: var(--card);
  color: var(--fg); border: 1px solid var(--line); border-radius: 6px; padding: 10px; }
button { margin-top: 8px; font: inherit; padding: 4px 16px; border-radius: 6px; border: 1px solid var(--line);
  background: var(--card); color: var(--fg); cursor: pointer; }
footer { margin-top: 40px; color: var(--muted); font-size: 12.5px; }
"#;

/// 1 ファイルで完結する HTML レポート（外部の CSS・画像・スクリプトを読まない）。
pub fn html(report: &Report, ctx: &Context<'_>) -> String {
    let lang = ctx.lang;
    let t = lang.texts();
    let e = escape_html;
    let mut h = String::new();

    let _ = write!(
        h,
        "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>{}</style>\n</head>\n<body>\n<main>\n",
        lang.code(),
        e(t.report_title),
        STYLE
    );

    let _ = write!(
        h,
        "<header>\n<p class=\"app\">ShutdownLens — {}</p>\n<h1 class=\"{}\">{}</h1>\n",
        e(t.app_tagline),
        status_class(&report.outcome),
        e(&headline(report, ctx))
    );
    for line in explanation(report, ctx) {
        let _ = writeln!(h, "<p>{}</p>", e(&line));
    }
    h.push_str("</header>\n");

    if !report.delays.is_empty() {
        let _ = write!(
            h,
            "<section>\n<h2>{}</h2>\n<p class=\"note\">{}</p>\n<ul class=\"items\">\n",
            e(t.section_delays),
            e(t.section_delays_note)
        );
        for d in &report.delays {
            let _ = write!(
                h,
                "<li><span class=\"name\">{}</span><span class=\"meta\">{} · {}</span><br><code>{}</code>",
                e(file_name(&d.path)),
                e(&lang.delay_line(d.count, d.total_ms)),
                e(&hms(ctx, d.first_at)),
                e(&mask_user_profile(&d.path, ctx.user_profile))
            );
            for hint in hints(&d.path, lang) {
                let _ = write!(h, "<span class=\"hint\">{}</span>", e(hint));
            }
            h.push_str("</li>\n");
        }
        h.push_str("</ul>\n</section>\n");
    }

    if !report.services.is_empty() {
        let _ = write!(
            h,
            "<section>\n<h2>{}</h2>\n<ul class=\"items\">\n",
            e(t.section_services)
        );
        for s in &report.services {
            let _ = writeln!(
                h,
                "<li><span class=\"name\">{}</span><span class=\"meta\">{} · {} · {}</span></li>",
                e(&s.service),
                e(service_desc(s.event_id, lang)),
                s.event_id,
                e(&hms(ctx, s.at))
            );
        }
        h.push_str("</ul>\n</section>\n");
    }

    if !report.hangs.is_empty() {
        let _ = write!(
            h,
            "<section>\n<h2>{}</h2>\n<ul class=\"items\">\n",
            e(t.section_hangs)
        );
        for a in &report.hangs {
            let _ = writeln!(
                h,
                "<li><span class=\"name\">{}</span><span class=\"meta\">{}</span><br><code>{}</code></li>",
                e(&a.app),
                e(&hms(ctx, a.at)),
                e(&mask_user_profile(&a.path, ctx.user_profile))
            );
        }
        h.push_str("</ul>\n</section>\n");
    }

    if !report.popups.is_empty() {
        let _ = write!(
            h,
            "<section>\n<h2>{}</h2>\n<ul class=\"items\">\n",
            e(t.section_popups)
        );
        for p in &report.popups {
            let _ = writeln!(
                h,
                "<li><span class=\"name\">{}</span><span class=\"meta\">{}</span><br>{}</li>",
                e(&p.caption),
                e(&hms(ctx, p.at)),
                e(&p.message)
            );
        }
        h.push_str("</ul>\n</section>\n");
    }

    if !report.com_timeouts.is_empty() {
        let _ = write!(
            h,
            "<section>\n<h2>{}</h2>\n<p class=\"note\">{}</p>\n<ul class=\"items\">\n",
            e(t.section_com),
            e(t.section_com_note)
        );
        for c in &report.com_timeouts {
            let _ = writeln!(
                h,
                "<li><code>{}</code><span class=\"meta\">{} · {}</span></li>",
                e(&c.server),
                e(&lang.times(c.count)),
                e(&hms(ctx, c.first_at))
            );
        }
        h.push_str("</ul>\n</section>\n");
    }

    let rows = details(report, ctx);
    if !rows.is_empty() {
        let _ = write!(h, "<section>\n<h2>{}</h2>\n<dl>\n", e(t.section_details));
        for (label, value) in rows {
            let _ = writeln!(h, "<dt>{}</dt><dd>{}</dd>", e(label), e(&value));
        }
        h.push_str("</dl>\n</section>\n");
    }

    let _ = write!(
        h,
        "<section>\n<h2>{}</h2>\n<textarea id=\"copy\" readonly>{}</textarea>\n<button id=\"copy-button\" type=\"button\">{}</button>\n</section>\n",
        e(t.section_copy),
        e(&text(report, ctx)),
        e(t.copy_button)
    );

    let _ = write!(
        h,
        "<footer>ShutdownLens {} — {}</footer>\n</main>\n<script>\ndocument.getElementById('copy-button').addEventListener('click', function () {{\n  var area = document.getElementById('copy');\n  area.select();\n  var done = function () {{ this.textContent = '{}'; }}.bind(this);\n  if (navigator.clipboard) {{ navigator.clipboard.writeText(area.value).then(done, function () {{ document.execCommand('copy'); done(); }}); }}\n  else {{ document.execCommand('copy'); done(); }}\n}});\n</script>\n</body>\n</html>\n",
        e(ctx.version),
        e(t.privacy_footer),
        e(t.copied)
    );
    h
}

// ---- Guard と check の表示 ----

/// 候補 1 つの呼び名（「mail-hub-mcp（python.exe）」）。
pub fn candidate_label(c: &Candidate, lang: Lang) -> String {
    lang.process_label(c.name.as_deref(), &c.exe_name, c.parent_name.as_deref())
}

/// 呼び名ごとにまとめる（venv の python.exe は親子 2 つになるので 1 つに数える）。並びは最初に出た順。
pub fn unique_labels(cands: &[Candidate], lang: Lang) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for c in cands {
        let label = candidate_label(c, lang);
        match out.iter_mut().find(|(l, _)| *l == label) {
            Some((_, n)) => *n += 1,
            None => out.push((label, 1)),
        }
    }
    out
}

/// 「a、b ほか 3 件」のように、最大 `max` 個まで名前を並べる。
pub fn names_summary(cands: &[Candidate], lang: Lang, max: usize) -> String {
    let labels = unique_labels(cands, lang);
    let shown: Vec<&str> = labels
        .iter()
        .take(max.max(1))
        .map(|(l, _)| l.as_str())
        .collect();
    let sep = match lang {
        Lang::Ja => "、",
        Lang::En => ", ",
    };
    lang.and_more(&shown.join(sep), labels.len().saturating_sub(shown.len()))
}

/// ShutdownBlockReasonCreate の上限（MAX_STR_BLOCKREASON = 256、NUL を含む）。
const MAX_BLOCK_REASON: usize = 255;

/// Windows 標準の画面に出す理由文。
pub fn block_reason(cands: &[Candidate], lang: Lang) -> String {
    let text = lang.block_reason(&names_summary(cands, lang, 1));
    if text.encode_utf16().count() <= MAX_BLOCK_REASON {
        return text;
    }
    let mut out = String::new();
    for ch in text.chars() {
        if out.encode_utf16().count() + ch.len_utf16() > MAX_BLOCK_REASON - 1 {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

/// `check` コマンドの表示。
pub fn check_text(cands: &[Candidate], lang: Lang, user_profile: Option<&str>) -> String {
    let mut out = String::new();
    for blocking in [true, false] {
        let level = if blocking { Level::Block } else { Level::Watch };
        let group: Vec<&Candidate> = cands.iter().filter(|c| c.level == level).collect();
        let _ = writeln!(out, "## {}", lang.check_heading(blocking));
        if group.is_empty() {
            let _ = writeln!(out, "- {}", lang.none_found());
        }
        for c in group {
            let path = c
                .exe_path
                .as_deref()
                .map(|p| mask_user_profile(p, user_profile))
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "- {}  pid {}\n  {}",
                candidate_label(c, lang),
                c.pid,
                path
            );
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{DelayedProcess, ShutdownKind, ShutdownStart};
    use crate::time::FixedOffset;

    fn cand(name: Option<&str>, exe: &str, parent: Option<&str>, level: Level) -> Candidate {
        Candidate {
            pid: 42,
            parent_pid: 0,
            exe_name: exe.into(),
            exe_path: Some(format!("C:\\Users\\taro\\x\\{exe}")),
            name: name.map(str::to_string),
            parent_name: parent.map(str::to_string),
            level,
        }
    }

    #[test]
    fn labels_are_deduplicated_in_order() {
        let cands = [
            cand(
                Some("mail-hub-mcp"),
                "python.exe",
                Some("claude.exe"),
                Level::Block,
            ),
            cand(
                Some("mail-hub-mcp"),
                "python.exe",
                Some("python.exe"),
                Level::Block,
            ),
            cand(None, "node.exe", Some("claude.exe"), Level::Block),
            cand(None, "uv.exe", None, Level::Block),
        ];
        assert_eq!(
            unique_labels(&cands, Lang::Ja),
            [
                ("mail-hub-mcp（python.exe）".to_string(), 2),
                ("node.exe（親: claude.exe）".to_string(), 1),
                ("uv.exe".to_string(), 1),
            ]
        );
        assert_eq!(
            names_summary(&cands, Lang::Ja, 2),
            "mail-hub-mcp（python.exe）、node.exe（親: claude.exe）ほか 1 件"
        );
        assert_eq!(
            names_summary(&cands, Lang::En, 1),
            "mail-hub-mcp (python.exe) and 2 others"
        );
        assert_eq!(
            block_reason(&cands, Lang::Ja),
            "mail-hub-mcp（python.exe）ほか 2 件が残っています。キャンセルして閉じてから、もう一度シャットダウンしてください"
        );
    }

    #[test]
    fn block_reason_fits_the_os_limit() {
        let long = "あ".repeat(400);
        let cands = [cand(Some(&long), "python.exe", None, Level::Block)];
        let r = block_reason(&cands, Lang::Ja);
        assert_eq!(r.encode_utf16().count(), MAX_BLOCK_REASON);
        assert!(r.ends_with('…'));
    }

    #[test]
    fn check_text_groups_and_masks() {
        let cands = [
            cand(Some("mail-hub-mcp"), "python.exe", None, Level::Block),
            cand(Some("watcher"), "node.exe", None, Level::Watch),
        ];
        let s = check_text(&cands, Lang::Ja, Some("C:\\Users\\taro"));
        assert!(s.starts_with("## 止める（過去 30 日"), "{s}");
        assert!(
            s.contains("- mail-hub-mcp（python.exe）  pid 42\n  %USERPROFILE%\\x\\python.exe"),
            "{s}"
        );
        assert!(s.contains("## 見張り"), "{s}");
        assert!(s.contains("- watcher（node.exe）"), "{s}");
        let empty = check_text(&[], Lang::En, None);
        assert_eq!(empty.matches("- None").count(), 2);
    }

    fn ts(s: &str) -> Timestamp {
        Timestamp::parse_iso8601(s).unwrap()
    }

    fn stuck_report() -> Report {
        Report {
            boot_at: Some(ts("2026-12-15T04:31:17Z")),
            start: Some(ShutdownStart {
                time: ts("2026-12-15T04:19:51Z"),
                kind: ShutdownKind::Restart,
                initiator: "C:\\Windows\\x\\StartMenuExperienceHost.exe".into(),
                reason: "その他 (計画外)".into(),
                by_windows_update: false,
                attempts: 1,
            }),
            end_at: None,
            outcome: Outcome::Stuck {
                stuck_secs: 641,
                forced_off_at: Some(ts("2026-12-15T04:30:33Z")),
            },
            delays: vec![DelayedProcess {
                path:
                    "C:\\Users\\Taro\\AppData\\Local\\uv\\cache\\archive-v0\\x\\Scripts\\python.exe"
                        .into(),
                count: 1,
                total_ms: 5000,
                first_at: ts("2026-12-15T04:19:55Z"),
            }],
            services: Vec::new(),
            com_timeouts: Vec::new(),
            popups: Vec::new(),
            hangs: Vec::new(),
        }
    }

    fn ctx(lang: Lang) -> Context<'static> {
        static JST: FixedOffset = FixedOffset(9 * 60);
        Context {
            lang,
            tz: &JST,
            user_profile: Some("C:\\Users\\taro"),
            version: "0.1.0",
        }
    }

    #[test]
    fn masks_only_whole_profile_prefix() {
        let p = Some("C:\\Users\\taro\\");
        assert_eq!(
            mask_user_profile("c:\\users\\TARO\\AppData\\x.exe", p),
            "%USERPROFILE%\\AppData\\x.exe"
        );
        assert_eq!(
            mask_user_profile("C:\\Users\\taro2\\x.exe", p),
            "C:\\Users\\taro2\\x.exe"
        );
        assert_eq!(mask_user_profile("C:\\Users\\taro", p), "%USERPROFILE%");
        assert_eq!(mask_user_profile("D:\\x.exe", p), "D:\\x.exe");
        assert_eq!(
            mask_user_profile("C:\\Users\\taro\\x", None),
            "C:\\Users\\taro\\x"
        );
        assert_eq!(mask_user_profile("C:\\x", Some("")), "C:\\x");
        // 先頭がマルチバイトでも落ちない
        assert_eq!(mask_user_profile("あいう", p), "あいう");
    }

    #[test]
    fn notification_names_the_cause() {
        let (title, body) = notification(&stuck_report(), &ctx(Lang::Ja));
        assert_eq!(title, "前回の再起動は完了しませんでした");
        assert!(body.starts_with("原因の候補：python.exe\n"), "{body}");
        let (title, _) = notification(&stuck_report(), &ctx(Lang::En));
        assert_eq!(title, "The last restart did not finish");
    }

    #[test]
    fn text_is_masked_and_complete() {
        let s = text(&stuck_report(), &ctx(Lang::Ja));
        assert!(
            s.contains("開始から 10 分 41 秒後に電源ボタンで強制終了されています。"),
            "{s}"
        );
        assert!(s.contains("- 開始: 2026-12-15 13:19:51（再起動）"), "{s}");
        assert!(
            s.contains("- 電源ボタンでの強制終了: 2026-12-15 13:30:33"),
            "{s}"
        );
        assert!(
            s.contains("python.exe — 1 回・計 5.0 秒待機 (13:19:55)"),
            "{s}"
        );
        assert!(
            s.contains("%USERPROFILE%\\AppData\\Local\\uv\\cache"),
            "{s}"
        );
        assert!(!s.to_lowercase().contains("taro"), "{s}");
    }

    #[test]
    fn html_escapes_and_masks() {
        let mut r = stuck_report();
        r.delays[0].path = "C:\\Users\\taro\\<script>alert(1)</script>.exe".into();
        let h = html(&r, &ctx(Lang::Ja));
        assert!(h.starts_with("<!DOCTYPE html>"));
        assert!(h.contains("<h1 class=\"bad\">前回の再起動は完了しませんでした</h1>"));
        assert!(h.contains("&lt;script&gt;alert(1)&lt;/script&gt;.exe"));
        assert!(!h.contains("<script>alert"));
        assert!(!h.to_lowercase().contains("taro"));
        // 外部のリソースを読まない
        assert!(!h.contains("http://") && !h.contains("https://"));
    }

    #[test]
    fn html_shows_hints_for_uv_python() {
        let h = html(&stuck_report(), &ctx(Lang::Ja));
        assert!(h.contains("uv / uvx で起動した Python のツール"));
        assert!(h.contains("ウィンドウを持たないことが多く"));
    }

    #[test]
    fn crashed_has_no_kind_in_headline() {
        let mut r = stuck_report();
        r.outcome = Outcome::Crashed;
        r.start = None;
        r.delays.clear();
        assert_eq!(
            headline(&r, &ctx(Lang::Ja)),
            "前回はシャットダウン操作なしに電源が切れました"
        );
        let (_, body) = notification(&r, &ctx(Lang::Ja));
        assert_eq!(body, "クリックでレポートを開きます");
    }
}
