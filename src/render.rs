//! 判定結果（`Report`）を、通知文・テキスト・HTML にする。OS には触らない。

use std::fmt::Write as _;

use crate::detect::{Candidate, Level};
use crate::history::HistoryEntry;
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

/// ユーザーのフォルダー名として伏せないもの（小文字）。
const SHARED_PROFILE_DIRS: &[&str] = &["public", "default", "default user", "all users"];
/// 伏せたユーザー名の代わりに入れる文字列。
const MASKED_USER: &str = "<user>";

/// パスの要素の終わりを示す文字か（Windows のファイル名に使えない文字と制御文字）。
/// 空白・アポストロフィ・日本語の句読点は名前に含まれうるので、終わりとはみなさない。
fn ends_path_element(c: char) -> bool {
    matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()
}

/// 外から来た文字列（パス、エラーダイアログの本文など）に含まれるユーザー名を伏せる。
/// - 自分の `%USERPROFILE%` の値は、文字列のどこにあっても `%USERPROFILE%` に置き換える
///   （直後がパスの区切りか文字列の終わりのときだけ。`C:\Users\taro yamada` は自分ではない）
/// - それ以外の `\Users\名前`（別のユーザー）は、次の区切りまでを丸ごと `<user>` に置き換える
///   （名前の後ろに文が続いていれば、その文も伏せる。漏らすより伏せすぎる側に倒す）
///
/// 大文字小文字は区別しない（ASCII のみ。日本語のユーザー名はそのまま比べる）。
pub fn mask_text(text: &str, profile: Option<&str>) -> String {
    let mut s = text.to_string();
    if let Some(profile) = profile.map(|p| p.trim_end_matches(['\\', '/']))
        && !profile.is_empty()
    {
        s = replace_profile(&s, profile);
        // TOML のエラー文などに出る、区切りが重なった書き方（`D:\\Profiles\\名前`）も伏せる
        let doubled = profile.replace('\\', "\\\\");
        if doubled != profile {
            s = replace_profile(&s, &doubled);
        }
    }
    mask_other_users(&s)
}

fn replace_profile(s: &str, profile: &str) -> String {
    // 親フォルダー（`C:\Users\` や `D:\Profiles\`）までの長さ。名前の部分だけを伏せるのに使う
    let parent_len = profile.rfind(['\\', '/']).map(|p| p + 1);
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let end = i + profile.len();
        if end <= s.len()
            && s.is_char_boundary(i)
            && s.is_char_boundary(end)
            && s[i..end].eq_ignore_ascii_case(profile)
        {
            match s[end..].chars().next() {
                None => {
                    out.push_str("%USERPROFILE%");
                    i = end;
                    continue;
                }
                Some(c) if ends_path_element(c) => {
                    out.push_str("%USERPROFILE%");
                    i = end;
                    continue;
                }
                Some(_) => {
                    // 自分の名前で始まる別の名前（`taro yamada`）か、名前の後ろに文が続いている。
                    // どちらか分からないので、次の区切りまでの要素ごと伏せる
                    if let Some(pl) = parent_len {
                        out.push_str(&s[i..i + pl]);
                        out.push_str(MASKED_USER);
                        i = end + s[end..].find(ends_path_element).unwrap_or(s.len() - end);
                        continue;
                    }
                }
            }
        }
        let ch = s[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8().max(1);
    }
    out
}

fn mask_other_users(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let found = rest
            .char_indices()
            .find(|&(i, _)| {
                rest[i..].get(..7).is_some_and(|w| {
                    w.eq_ignore_ascii_case("\\users\\") || w.eq_ignore_ascii_case("/users/")
                })
            })
            .map(|(i, _)| i);
        let Some(pos) = found else {
            out.push_str(rest);
            return out;
        };
        let mut after = pos + 7;
        // 区切りが重なっていても（TOML の文字列の `C:\\Users\\名前` など）、その先の名前を伏せる
        after += rest[after..]
            .chars()
            .take_while(|c| matches!(c, '\\' | '/'))
            .count();
        out.push_str(&rest[..after]);
        let tail = &rest[after..];
        let name_len = tail.find(ends_path_element).unwrap_or(tail.len());
        let name = &tail[..name_len];
        let keep = name.is_empty()
            || name.starts_with(['%', '<'])
            || SHARED_PROFILE_DIRS.contains(&name.trim().to_lowercase().as_str());
        out.push_str(if keep { name } else { MASKED_USER });
        rest = &tail[name_len..];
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

/// 操作の種類。判別できなかったときは OS の文言をそのまま出すので、伏せ字をかける。
fn kind_label(report: &Report, ctx: &Context<'_>) -> String {
    let kind = match &report.start {
        Some(s) => ctx.lang.kind(&s.kind),
        None => ctx.lang.kind(&crate::report::ShutdownKind::PowerOff),
    };
    mask_text(&kind, ctx.user_profile)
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
            lang.headline_slow(&kind_label(report, ctx), &lang.duration(*duration_secs))
        }
        Outcome::Stuck { .. } => lang.headline_stuck(&kind_label(report, ctx)),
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
            format!(
                "{}（{}）",
                time(ctx, s.time),
                mask_text(&lang.kind(&s.kind), ctx.user_profile)
            ),
        ));
        rows.push((t.label_initiator, mask_text(&s.initiator, ctx.user_profile)));
        if !s.reason.is_empty() {
            rows.push((t.label_reason, mask_text(&s.reason, ctx.user_profile)));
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
    if let Some(stage) = report.stage {
        rows.push((lang.stage_label(), lang.stage(stage).to_string()));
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
                mask_text(&d.path, ctx.user_profile)
            );
        }
    }
    if let Some(g) = &report.guard {
        let _ = writeln!(out, "\n## {}", lang.section_guard());
        let _ = writeln!(
            out,
            "{}",
            lang.guard_note(g.decision, g.closed_and_continued)
        );
        for name in &g.candidates {
            let _ = writeln!(out, "- {}", mask_text(name, ctx.user_profile));
        }
    }
    if !report.services.is_empty() {
        let _ = writeln!(out, "\n## {} (Service Control Manager)", t.section_services);
        for s in &report.services {
            let _ = writeln!(
                out,
                "- {} — {} ({}, {})",
                mask_text(&s.service, ctx.user_profile),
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
                mask_text(&h.app, ctx.user_profile),
                hms(ctx, h.at),
                mask_text(&h.path, ctx.user_profile)
            );
        }
    }
    if !report.popups.is_empty() {
        let _ = writeln!(out, "\n## {} (Application Popup 26)", t.section_popups);
        for p in &report.popups {
            let _ = writeln!(
                out,
                "- {}: {} ({})",
                mask_text(&p.caption, ctx.user_profile),
                mask_text(&p.message, ctx.user_profile),
                hms(ctx, p.at)
            );
        }
    }
    if !report.com_timeouts.is_empty() {
        let _ = writeln!(out, "\n## {} (DistributedCOM 10010)", t.section_com);
        for c in &report.com_timeouts {
            let _ = writeln!(
                out,
                "- {} — {} ({})",
                mask_text(&c.server, ctx.user_profile),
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

pub(crate) const STYLE: &str = r#"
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
                e(&mask_text(&d.path, ctx.user_profile))
            );
            for hint in hints(&d.path, lang) {
                let _ = write!(h, "<span class=\"hint\">{}</span>", e(hint));
            }
            h.push_str("</li>\n");
        }
        h.push_str("</ul>\n</section>\n");
    }

    if let Some(g) = &report.guard {
        let _ = write!(
            h,
            "<section>\n<h2>{}</h2>\n<p>{}</p>\n<ul class=\"items\">\n",
            e(lang.section_guard()),
            e(lang.guard_note(g.decision, g.closed_and_continued))
        );
        for name in &g.candidates {
            let _ = writeln!(
                h,
                "<li><span class=\"name\">{}</span></li>",
                e(&mask_text(name, ctx.user_profile))
            );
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
                e(&mask_text(&s.service, ctx.user_profile)),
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
                e(&mask_text(&a.app, ctx.user_profile)),
                e(&hms(ctx, a.at)),
                e(&mask_text(&a.path, ctx.user_profile))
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
                e(&mask_text(&p.caption, ctx.user_profile)),
                e(&hms(ctx, p.at)),
                e(&mask_text(&p.message, ctx.user_profile))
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
                e(&mask_text(&c.server, ctx.user_profile)),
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
    crate::detect::one_line(
        &lang.process_label(c.name.as_deref(), &c.exe_name, c.parent_name.as_deref()),
        160,
    )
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
    fit_utf16(
        lang.block_reason(&names_summary(cands, lang, 1)),
        MAX_BLOCK_REASON,
    )
}

/// UTF-16 で `max` 単位を超えたら切って「…」を付ける（名前は 160 文字までなので通常は切れない。念のため）。
fn fit_utf16(text: String, max: usize) -> String {
    if text.encode_utf16().count() <= max {
        return text;
    }
    let mut out = String::new();
    let mut units = 0;
    for ch in text.chars() {
        if units + ch.len_utf16() > max.saturating_sub(1) {
            break;
        }
        units += ch.len_utf16();
        out.push(ch);
    }
    out.push('…');
    out
}

/// `check` の 1 行。呼び名・理由・exe のパスがすべて同じ候補をまとめたもの（SPEC 4.5）。
struct CheckRow<'a> {
    label: String,
    why: crate::detect::Why,
    exe_path: Option<&'a str>,
    pids: Vec<u32>,
}

/// 同じ候補を 1 行にまとめる。並びは最初に出た順。
fn check_rows<'a>(cands: impl Iterator<Item = &'a Candidate>, lang: Lang) -> Vec<CheckRow<'a>> {
    let mut rows: Vec<CheckRow<'a>> = Vec::new();
    for c in cands {
        let label = candidate_label(c, lang);
        let exe_path = c.exe_path.as_deref();
        match rows
            .iter_mut()
            .find(|r| r.label == label && r.why == c.why && r.exe_path == exe_path)
        {
            Some(row) => row.pids.push(c.pid),
            None => rows.push(CheckRow {
                label,
                why: c.why,
                exe_path,
                pids: vec![c.pid],
            }),
        }
    }
    rows
}

/// `check` コマンドの表示。
pub fn check_text(cands: &[Candidate], lang: Lang, user_profile: Option<&str>) -> String {
    let mut out = String::new();
    for blocking in [true, false] {
        let level = if blocking { Level::Block } else { Level::Watch };
        let rows = check_rows(cands.iter().filter(|c| c.level == level), lang);
        let _ = writeln!(out, "## {}", lang.check_heading(blocking));
        if rows.is_empty() {
            let _ = writeln!(out, "- {}", lang.none_found());
        }
        for row in rows {
            let path = row
                .exe_path
                .map(|p| mask_text(p, user_profile))
                .unwrap_or_default();
            let count = if row.pids.len() > 1 {
                format!(" ×{}", row.pids.len())
            } else {
                String::new()
            };
            let pids: Vec<String> = row.pids.iter().map(u32::to_string).collect();
            let _ = writeln!(
                out,
                "- {}{}  [{}]  pid {}\n  {}",
                row.label,
                count,
                lang.why_tag(row.why),
                pids.join(", "),
                path
            );
        }
        out.push('\n');
    }
    out
}

// ---- 履歴 ----

/// 履歴の 1 行を表の値にする（日時、結果、所要、遅らせたプロセス、ShutdownLens）。
fn history_row(e: &HistoryEntry, ctx: &Context<'_>) -> [String; 5] {
    let lang = ctx.lang;
    let when = e
        .start
        .or(e.boot)
        .map_or_else(String::new, |ms| time(ctx, Timestamp::from_unix_millis(ms)));
    let took = e
        .duration_secs
        .map(|s| lang.duration(s))
        .unwrap_or_default();
    let mut names: Vec<String> = Vec::new();
    for d in &e.delayed {
        let n = file_name(&d.path).to_string();
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let delayed = mask_text(&names.join(", "), ctx.user_profile);
    let guard = e
        .guard
        .as_ref()
        .map(|g| {
            lang.guard_word(g.decision, g.closed_and_continued)
                .to_string()
        })
        .unwrap_or_default();
    [
        when,
        lang.outcome_word(&e.outcome).to_string(),
        took,
        delayed,
        guard,
    ]
}

/// `history` コマンドの表示（新しい順）。
pub fn history_text(entries: &[HistoryEntry], ctx: &Context<'_>) -> String {
    let lang = ctx.lang;
    if entries.is_empty() {
        return format!("{}\n", lang.history_empty());
    }
    let mut out = String::new();
    let cols = lang.history_columns();
    let _ = writeln!(out, "{}", cols.join(" | "));
    for e in entries.iter().rev() {
        let row = history_row(e, ctx);
        let _ = writeln!(out, "{}", row.join(" | "));
    }
    out
}

/// 履歴の HTML（新しい順）。
pub fn history_html(entries: &[HistoryEntry], ctx: &Context<'_>) -> String {
    let lang = ctx.lang;
    let e = escape_html;
    let mut h = String::new();
    let _ = write!(
        h,
        "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>{}\ntable {{ border-collapse: collapse; width: 100%; font-size: 14px; }}\nth, td {{ text-align: left; padding: 6px 10px; border-bottom: 1px solid var(--line); vertical-align: top; }}\nth {{ color: var(--muted); font-weight: 600; }}\n</style>\n</head>\n<body>\n<main>\n<p class=\"app\">ShutdownLens</p>\n<h1>{}</h1>\n",
        lang.code(),
        e(lang.history_title()),
        STYLE,
        e(lang.history_title())
    );
    if entries.is_empty() {
        let _ = writeln!(h, "<p>{}</p>", e(lang.history_empty()));
    } else {
        h.push_str("<table>\n<tr>");
        for c in lang.history_columns() {
            let _ = write!(h, "<th>{}</th>", e(c));
        }
        h.push_str("</tr>\n");
        for entry in entries.iter().rev() {
            h.push_str("<tr>");
            for v in history_row(entry, ctx) {
                let _ = write!(h, "<td>{}</td>", e(&v));
            }
            h.push_str("</tr>\n");
        }
        h.push_str("</table>\n");
    }
    let _ = write!(
        h,
        "<footer>ShutdownLens {} — {}</footer>\n</main>\n</body>\n</html>\n",
        e(ctx.version),
        e(lang.texts().privacy_footer)
    );
    h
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
            why: if level == Level::Block {
                crate::detect::Why::Record
            } else {
                crate::detect::Why::Heuristic
            },
            has_visible_window: false,
            created: None,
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
        for lang in [Lang::Ja, Lang::En] {
            let r = block_reason(&cands, lang);
            assert!(r.encode_utf16().count() <= MAX_BLOCK_REASON, "{r}");
        }
        // 上限を超えたときの切り方（サロゲートペアを途中で切らない）
        let cut = fit_utf16("😀".repeat(200), MAX_BLOCK_REASON);
        assert_eq!(cut.encode_utf16().count(), 254 + 1);
        assert!(cut.ends_with('…'));
        assert_eq!(fit_utf16("short".into(), 10), "short");
    }

    #[test]
    fn check_text_groups_and_masks() {
        let cands = [
            cand(Some("mail-hub-mcp"), "python.exe", None, Level::Block),
            cand(Some("watcher"), "node.exe", None, Level::Watch),
        ];
        let s = check_text(&cands, Lang::Ja, Some("C:\\Users\\taro"));
        assert!(s.starts_with("## 止める（遅らせた記録"), "{s}");
        assert!(
            s.contains(
                "- mail-hub-mcp（python.exe）  [記録あり]  pid 42\n  %USERPROFILE%\\x\\python.exe"
            ),
            "{s}"
        );
        assert!(s.contains("## 見張り"), "{s}");
        assert!(s.contains("- watcher（node.exe）"), "{s}");
        let empty = check_text(&[], Lang::En, None);
        assert_eq!(empty.matches("- None").count(), 2);
    }

    #[test]
    fn check_text_merges_the_same_process_into_one_line() {
        let with = |pid: u32, f: &dyn Fn(&mut Candidate)| {
            let mut c = cand(Some("server-pdf"), "node.exe", None, Level::Watch);
            c.pid = pid;
            f(&mut c);
            c
        };
        let cands = [
            with(10, &|_| {}),
            with(11, &|_| {}),
            // exe の場所が違う → まとめない
            with(12, &|c| c.exe_path = Some("D:\\other\\node.exe".into())),
            // 段が違う → 別の見出しの下
            with(13, &|c| {
                c.level = Level::Block;
                c.why = crate::detect::Why::Record;
            }),
            // 理由が違う → まとめない
            with(14, &|c| {
                c.level = Level::Block;
                c.why = crate::detect::Why::Child;
            }),
            // 間に別のものを挟んでも、最初に出た行にまとまる
            with(15, &|_| {}),
        ];
        let s = check_text(&cands, Lang::Ja, Some("C:\\Users\\taro"));
        let expected = format!(
            "## {}\n\
             - server-pdf（node.exe）  [記録あり]  pid 13\n  %USERPROFILE%\\x\\node.exe\n\
             - server-pdf（node.exe）  [止める対象の子]  pid 14\n  %USERPROFILE%\\x\\node.exe\n\
             \n\
             ## {}\n\
             - server-pdf（node.exe） ×3  [記録なし]  pid 10, 11, 15\n  %USERPROFILE%\\x\\node.exe\n\
             - server-pdf（node.exe）  [記録なし]  pid 12\n  D:\\other\\node.exe\n\
             \n",
            Lang::Ja.check_heading(true),
            Lang::Ja.check_heading(false),
        );
        assert_eq!(s, expected);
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
            stage: None,
            guard: None,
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
    fn masks_profile_anywhere_and_other_users() {
        let p = Some("C:\\Users\\taro\\");
        let m = |s: &str| mask_text(s, p);
        assert_eq!(
            m("c:\\users\\TARO\\AppData\\x.exe"),
            "%USERPROFILE%\\AppData\\x.exe"
        );
        assert_eq!(m("C:\\Users\\taro"), "%USERPROFILE%");
        // 文の途中にあっても伏せる
        assert_eq!(
            m("ファイル C:\\Users\\Taro\\a.txt を開けません"),
            "ファイル %USERPROFILE%\\a.txt を開けません"
        );
        // 名前が続く別のフォルダーは自分ではないが、別のユーザーとして伏せる
        assert_eq!(m("C:\\Users\\taro2\\x.exe"), "C:\\Users\\<user>\\x.exe");
        assert_eq!(m("D:\\Users\\hanako\\x"), "D:\\Users\\<user>\\x");
        assert_eq!(m("C:/Users/Ken Ito/x"), "C:/Users/<user>/x");
        // 共有のフォルダーはそのまま
        assert_eq!(
            m("C:\\Users\\Public\\Desktop"),
            "C:\\Users\\Public\\Desktop"
        );
        assert_eq!(m("D:\\x.exe"), "D:\\x.exe");
        assert_eq!(
            mask_text("C:\\Users\\taro\\x", None),
            "C:\\Users\\<user>\\x"
        );
        assert_eq!(mask_text("C:\\x", Some("")), "C:\\x");
        // 日本語のユーザー名と、マルチバイトの文字列
        assert_eq!(
            mask_text(
                "C:\\Users\\太郎\\x と C:\\Users\\花子\\y",
                Some("C:\\Users\\太郎")
            ),
            "%USERPROFILE%\\x と C:\\Users\\<user>\\y"
        );
        assert_eq!(m("あいう"), "あいう");
        assert_eq!(m("末尾 C:\\Users\\"), "末尾 C:\\Users\\");
    }

    /// Codex の 2 回目のレビューで見つかった伏せ漏れ
    #[test]
    fn masks_whole_folder_names() {
        let p = Some("C:\\Users\\taro");
        let m = |s: &str| mask_text(s, p);
        // 自分の名前で始まる別のフォルダー（空白入り）は、自分として一部だけ置き換えない
        assert_eq!(m("C:\\Users\\taro yamada\\x"), "C:\\Users\\<user>\\x");
        // アポストロフィ入りの名前
        assert_eq!(m("C:\\Users\\O'Connor\\x"), "C:\\Users\\<user>\\x");
        // 長い名前も末尾まで伏せる
        let long = format!("C:\\Users\\{}\\x", "n".repeat(200));
        assert_eq!(m(&long), "C:\\Users\\<user>\\x");
        // 名前の後ろに文が続くときは、文ごと伏せる（漏らすより伏せすぎる）
        assert_eq!(m("C:\\Users\\hanako を開けません"), "C:\\Users\\<user>");
        // 自分のパスの直後が区切りなら置き換える
        assert_eq!(m("\"C:\\Users\\taro\" x"), "\"%USERPROFILE%\" x");
        // 区切りが重なっている（TOML のエラー文に出る設定の行）
        assert_eq!(
            m(r#"include = ["C:\\Users\\hanako\\x.exe"]"#),
            r#"include = ["C:\\Users\\<user>\\x.exe"]"#
        );
        assert_eq!(m("C://Users//hanako//x"), "C://Users//<user>//x");
    }

    /// Codex の 3 回目のレビューで見つかった伏せ漏れ（プロファイルが C:\Users 以外にある）
    #[test]
    fn masks_profile_outside_users_folder() {
        let p = Some("D:\\Profiles\\taro");
        let m = |s: &str| mask_text(s, p);
        assert_eq!(m("D:\\Profiles\\taro を開けません"), "D:\\Profiles\\<user>");
        assert_eq!(m("D:\\Profiles\\taro yamada\\x"), "D:\\Profiles\\<user>\\x");
        assert_eq!(m("D:\\Profiles\\taro\\x"), "%USERPROFILE%\\x");
        assert_eq!(m("D:\\Profiles\\TARO"), "%USERPROFILE%");
        // 区切りが重なった書き方（TOML のエラー文）
        assert_eq!(
            m(r#"include = ["D:\\Profiles\\taro\\x.exe"]"#),
            r#"include = ["%USERPROFILE%\\x.exe"]"#
        );
        assert_eq!(
            m(r#"["D:\\Profiles\\taro yamada\\x.exe"]"#),
            r#"["D:\\Profiles\\<user>\\x.exe"]"#
        );
        // 区切りのないプロファイル（異常な値）でも落ちない
        assert_eq!(mask_text("taro x", Some("taro")), "taro x");
    }

    #[test]
    fn unknown_shutdown_kind_is_masked() {
        let mut r = stuck_report();
        if let Some(s) = r.start.as_mut() {
            s.kind = ShutdownKind::Other("C:\\Users\\hanako\\x".into());
        }
        for out in [text(&r, &ctx(Lang::Ja)), html(&r, &ctx(Lang::Ja))] {
            assert!(!out.contains("hanako"), "{out}");
        }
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
    fn every_external_string_is_masked() {
        use crate::report::{AppHang, ComTimeout, Popup, ServiceProblem};
        let mut r = stuck_report();
        let at = ts("2026-12-15T04:20:00Z");
        r.popups.push(Popup {
            caption: "C:\\Users\\taro\\app.exe - エラー".into(),
            message: "C:\\Users\\hanako\\data.db を開けません".into(),
            at,
        });
        r.hangs.push(AppHang {
            app: "C:\\Users\\taro\\tool.exe".into(),
            path: "C:\\Users\\hanako\\tool.exe".into(),
            at,
        });
        r.services.push(ServiceProblem {
            event_id: 7011,
            service: "svc C:\\Users\\taro".into(),
            at,
        });
        r.com_timeouts.push(ComTimeout {
            server: "C:\\Users\\hanako\\com.dll".into(),
            count: 1,
            first_at: at,
        });
        if let Some(s) = r.start.as_mut() {
            s.reason = "C:\\Users\\taro\\x".into();
        }
        for lang in [Lang::Ja, Lang::En] {
            for out in [text(&r, &ctx(lang)), html(&r, &ctx(lang))] {
                let lower = out.to_lowercase();
                assert!(
                    !lower.contains("taro") && !lower.contains("hanako"),
                    "{out}"
                );
            }
        }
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
