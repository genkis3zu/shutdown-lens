//! 「残っているとシャットダウンが止まりそうなプロセス」の判定（SPEC 4.4）。OS には触らない。
//!
//! 候補は 2 段に分ける。
//! - 止める：ウィンドウのないインタープリターで、exe のパスが過去 30 日の winsrvext 100 に出ている
//! - 見張り：ウィンドウのないインタープリターだが、実績はない（一覧に出すだけ）

use std::collections::{HashMap, HashSet};

use crate::config::Pattern;
use crate::event::Event;
use crate::report::file_name;
use crate::report::source::{PROCESS_DELAYED_SHUTDOWN, WINSRVEXT};

/// ウィンドウを持たずに動くことが多い exe（SPEC 4.4 の既定値）。
pub const DEFAULT_INTERPRETERS: &[&str] = &[
    "python.exe",
    "pythonw.exe",
    "node.exe",
    "bun.exe",
    "deno.exe",
    "uv.exe",
    "uvx.exe",
    "java.exe",
    "javaw.exe",
    "dotnet.exe",
    "ruby.exe",
    "php.exe",
];

/// OS から集めたプロセス 1 つの情報。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: u32,
    /// 取れなければ `None`（別セッション扱い）
    pub session_id: Option<u32>,
    pub exe_name: String,
    /// 開けなかった（別ユーザー等）なら `None`
    pub exe_path: Option<String>,
    pub command_line: Option<String>,
    pub has_visible_window: bool,
    /// 起動時刻（FILETIME の値）。閉じる前に、PID が使い回されていないかを確かめるのに使う
    pub created: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Guard が止める
    Block,
    /// 一覧に出すだけ
    Watch,
}

/// 候補になった理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// 設定の include に一致
    Include,
    /// 学習リストで承認済み
    Learned,
    /// インタープリターで、過去にシャットダウンを遅らせた記録がある
    Record,
    /// 止める段のプロセスの子（venv の python.exe など）
    Child,
    /// インタープリターだが記録はない（見張り）
    Heuristic,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub pid: u32,
    pub parent_pid: u32,
    pub exe_name: String,
    pub exe_path: Option<String>,
    /// コマンドラインから作った名前（`mail-hub-mcp` など）。作れなければ `None`
    pub name: Option<String>,
    pub parent_name: Option<String>,
    pub level: Level,
    pub why: Why,
    /// 見えるトップレベルウィンドウを持つ（閉じるときは先に WM_CLOSE を送る）
    pub has_visible_window: bool,
    /// 起動時刻（FILETIME の値）
    pub created: Option<u64>,
}

pub struct Rules<'a> {
    pub interpreters: &'a [String],
    /// 設定の include（止める段）
    pub include: &'a [Pattern],
    /// 設定の ignore（候補にしない。include や学習リストより優先）
    pub ignore: &'a [Pattern],
    /// 学習リストで承認された exe のパス（小文字）
    pub learned: &'a HashSet<String>,
    /// `%SystemRoot%`（この下の exe は対象外）
    pub system_root: Option<&'a str>,
    pub self_pid: u32,
    pub session_id: u32,
    /// 過去にシャットダウンを遅らせた exe のパス（小文字）
    pub delayed_paths: &'a HashSet<String>,
}

impl Rules<'_> {
    pub fn is_interpreter(&self, exe_name: &str) -> bool {
        self.interpreters
            .iter()
            .any(|i| i.eq_ignore_ascii_case(exe_name))
    }

    /// 詳しく調べる（開いてパスやコマンドラインを取る）べき exe 名か。
    pub fn wants_details(&self, exe_name: &str) -> bool {
        self.is_interpreter(exe_name)
            || self
                .include
                .iter()
                .any(|p| p.is_path() || p.matches(exe_name, None))
            || self
                .learned
                .iter()
                .any(|path| crate::report::file_name(path).eq_ignore_ascii_case(exe_name))
    }
}

/// イベントから、シャットダウンを遅らせた exe のパス（小文字）を集める。
pub fn delayed_paths(events: &[Event]) -> HashSet<String> {
    delay_counts(events).into_keys().collect()
}

/// イベントから、シャットダウンを遅らせた exe のパス（小文字）ごとの回数を数える。
pub fn delay_counts(events: &[Event]) -> HashMap<String, u32> {
    let mut counts = HashMap::new();
    for path in events
        .iter()
        .filter(|e| e.is(WINSRVEXT, PROCESS_DELAYED_SHUTDOWN))
        .filter_map(|e| e.data("ProcessImageFileNameWin32"))
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
    {
        *counts.entry(path).or_insert(0) += 1;
    }
    counts
}

/// 候補を、止めるもの → 見張り、名前順に並べて返す。
pub fn find_candidates(procs: &[ProcessInfo], rules: &Rules<'_>) -> Vec<Candidate> {
    let names: HashMap<u32, &str> = procs.iter().map(|p| (p.pid, p.exe_name.as_str())).collect();
    let system_root = rules
        .system_root
        .map(|r| format!("{}\\", r.trim_end_matches('\\').to_lowercase()));

    let mut out: Vec<Candidate> = procs
        .iter()
        .filter(|p| p.pid != rules.self_pid && p.session_id == Some(rules.session_id))
        .filter_map(|p| {
            // パスが取れない＝開けなかった・別ユーザー
            let path = p.exe_path.as_deref()?;
            let lower = path.to_lowercase();
            if system_root.as_deref().is_some_and(|r| lower.starts_with(r)) {
                return None;
            }
            if rules
                .ignore
                .iter()
                .any(|i| i.matches(&p.exe_name, Some(path)))
            {
                return None;
            }
            let why = if rules
                .include
                .iter()
                .any(|i| i.matches(&p.exe_name, Some(path)))
            {
                Why::Include
            } else if rules.learned.contains(&lower) {
                Why::Learned
            } else if rules.is_interpreter(&p.exe_name) && !p.has_visible_window {
                if rules.delayed_paths.contains(&lower) {
                    Why::Record
                } else {
                    Why::Heuristic
                }
            } else {
                return None;
            };
            Some(Candidate {
                pid: p.pid,
                parent_pid: p.parent_pid,
                exe_name: p.exe_name.clone(),
                exe_path: Some(path.to_string()),
                name: p.command_line.as_deref().and_then(display_name),
                parent_name: names.get(&p.parent_pid).map(|s| s.to_string()),
                level: if why == Why::Heuristic {
                    Level::Watch
                } else {
                    Level::Block
                },
                why,
                has_visible_window: p.has_visible_window,
                created: p.created,
            })
        })
        .collect();
    promote_children(&mut out);
    out.sort_by(|a, b| {
        (a.level, a.name.as_deref(), &a.exe_name).cmp(&(b.level, b.name.as_deref(), &b.exe_name))
    });
    out
}

/// 親が「止める」段なら、子も「止める」段にする。
/// venv の python.exe は本体の python.exe を子として起動するので、親子で 1 つのプログラムになる。
fn promote_children(cands: &mut [Candidate]) {
    loop {
        let blocking: HashSet<u32> = cands
            .iter()
            .filter(|c| c.level == Level::Block)
            .map(|c| c.pid)
            .collect();
        let mut changed = false;
        for c in cands.iter_mut() {
            if c.level == Level::Watch && blocking.contains(&c.parent_pid) {
                c.level = Level::Block;
                c.why = Why::Child;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

/// コマンドラインを引数に分ける（CommandLineToArgvW と同じ規則）。
pub fn split_command_line(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut args = Vec::new();
    let mut i = 0;

    // 最初の引数（プログラム名）は、引用符で囲まれていれば次の引用符まで。\ は特別扱いしない
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    if i < chars.len() {
        let mut prog = String::new();
        if chars[i] == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                prog.push(chars[i]);
                i += 1;
            }
            i += 1;
        } else {
            while i < chars.len() && !chars[i].is_whitespace() {
                prog.push(chars[i]);
                i += 1;
            }
        }
        args.push(prog);
    }

    loop {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let mut arg = String::new();
        let mut in_quotes = false;
        while i < chars.len() {
            let c = chars[i];
            if c == '\\' {
                let start = i;
                while i < chars.len() && chars[i] == '\\' {
                    i += 1;
                }
                let n = i - start;
                if i < chars.len() && chars[i] == '"' {
                    arg.extend(std::iter::repeat_n('\\', n / 2));
                    if n % 2 == 1 {
                        arg.push('"');
                        i += 1;
                    }
                } else {
                    arg.extend(std::iter::repeat_n('\\', n));
                }
            } else if c == '"' {
                if in_quotes && chars.get(i + 1) == Some(&'"') {
                    arg.push('"');
                    i += 2;
                } else {
                    in_quotes = !in_quotes;
                    i += 1;
                }
            } else if c.is_whitespace() && !in_quotes {
                break;
            } else {
                arg.push(c);
                i += 1;
            }
        }
        args.push(arg);
    }
    args
}

/// パスを `\` 区切りの要素に分け、空の要素・`.`・`..` を片づける。
fn path_segments(path: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for seg in path.split(['\\', '/']) {
        match seg {
            "" | "." => {}
            ".." => {
                if out.len() > 1 {
                    out.pop();
                }
            }
            s => out.push(s.to_string()),
        }
    }
    out
}

/// それだけでは何のプログラムか分からないファイル名（拡張子なし、小文字）。
const GENERIC_FILES: &[&str] = &[
    "index", "main", "server", "app", "run", "cli", "plugin", "__main__", "start", "launcher",
];
/// 名前に使わないフォルダー名（小文字）。
const GENERIC_DIRS: &[&str] = &[
    "bin", "dist", "src", "lib", "build", "out", "scripts", ".venv", "venv", "env", "app", "server",
];

fn strip_extension(file: &str) -> &str {
    match file.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && (1..=4).contains(&ext.len())
                && ext.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            stem
        }
        _ => file,
    }
}

/// スクリプトのパスから名前を作る。
/// - `node_modules` の中ならパッケージ名（`@scope/name` も）
/// - ファイル名が `server.py` や `index.js` のようにありふれていれば、意味のある親フォルダー名
/// - それ以外はファイル名（拡張子なし）
pub fn script_name(path: &str) -> Option<String> {
    let segs = path_segments(path);
    if let Some(pos) = segs
        .iter()
        .rposition(|s| s.eq_ignore_ascii_case("node_modules"))
    {
        let first = segs.get(pos + 1)?;
        if first.starts_with('@') {
            let second = segs.get(pos + 2)?;
            return Some(format!("{first}/{second}"));
        }
        if first != ".bin" {
            return Some(first.clone());
        }
    }
    let file = segs.last()?;
    let stem = strip_extension(file);
    if !GENERIC_FILES.contains(&stem.to_lowercase().as_str()) {
        return Some(stem.to_string());
    }
    segs[..segs.len() - 1]
        .iter()
        .rev()
        .find(|d| !GENERIC_DIRS.contains(&d.to_lowercase().as_str()) && !d.ends_with(':'))
        .cloned()
        .or_else(|| Some(stem.to_string()))
}

/// npm のパッケージ指定から版を落とす（`@scope/pkg@1.2` → `@scope/pkg`）。
fn strip_package_version(spec: &str) -> &str {
    match spec.rfind('@') {
        Some(i) if i > 0 => &spec[..i],
        _ => spec,
    }
}

/// オプション（`-` で始まる）を飛ばして、最初の位置引数の位置を返す。
/// `with_value` にあるオプションは次の引数も飛ばす。`stop` にあるオプションが来たら `None`。
fn first_positional(args: &[String], with_value: &[&str], stop: &[&str]) -> Option<usize> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if stop.contains(&a) {
            return None;
        }
        if a.starts_with('-') && a.len() > 1 {
            i += if with_value.contains(&a) { 2 } else { 1 };
            continue;
        }
        return Some(i);
    }
    None
}

/// 表示名の長さの上限（文字数）。
const MAX_NAME_CHARS: usize = 80;

/// 改行などの制御文字を空白に置き換え、`max` 文字を超えたら切って「…」を付ける。
/// 他のプロセスのコマンドラインに由来する文字列を、理由文やログに 1 行で出すために使う。
pub fn one_line(s: &str, max: usize) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// コマンドラインから、人が見て分かる名前を作る（SPEC 4.4）。作れなければ `None`。
/// 名前は 1 行・80 文字以内にする。
pub fn display_name(command_line: &str) -> Option<String> {
    raw_display_name(command_line)
        .map(|n| one_line(&n, MAX_NAME_CHARS))
        .filter(|n| !n.is_empty())
}

fn raw_display_name(command_line: &str) -> Option<String> {
    let args = split_command_line(command_line);
    let exe = file_name(args.first()?).to_lowercase();
    let exe = exe.trim_end_matches(".exe");
    let rest = &args[1..];

    match exe {
        "python" | "pythonw" | "python3" | "ruby" | "php" => {
            let mut i = 0;
            while i < rest.len() {
                let a = rest[i].as_str();
                match a {
                    "-m" => return rest.get(i + 1).cloned(),
                    "-c" => return None,
                    "-W" | "-X" => i += 2,
                    _ if a.starts_with('-') && a.len() > 1 => i += 1,
                    _ => return script_name(a),
                }
            }
            None
        }
        "node" | "bun" | "deno" => {
            const WITH_VALUE: &[&str] = &[
                "-r",
                "--require",
                "--import",
                "--loader",
                "--experimental-loader",
                "--inspect-port",
                "--title",
                "--env-file",
                "--input-type",
                "-C",
                "--conditions",
                "--config",
            ];
            const STOP: &[&str] = &["-e", "--eval", "-p", "--print"];
            let mut rest = rest;
            if matches!(exe, "bun" | "deno")
                && rest
                    .first()
                    .is_some_and(|a| matches!(a.as_str(), "run" | "x"))
            {
                rest = &rest[1..];
            }
            let i = first_positional(rest, WITH_VALUE, STOP)?;
            let script = &rest[i];
            let file = file_name(script).to_lowercase();
            if file == "npx-cli.js" || file == "npm-cli.js" {
                // npx の後ろのパッケージ名（`exec` は飛ばす）
                let after = &rest[i + 1..];
                let after = match after.first() {
                    Some(a) if a == "exec" => &after[1..],
                    _ => after,
                };
                let j = first_positional(after, &["-p", "--package", "-c", "--call"], &[])?;
                return Some(strip_package_version(&after[j]).to_string());
            }
            script_name(script)
        }
        "uv" | "uvx" => {
            const WITH_VALUE: &[&str] = &[
                "--directory",
                "--project",
                "--with",
                "--from",
                "--python",
                "-p",
                "--index-url",
                "--extra",
                "--env-file",
                "-w",
                "--cache-dir",
                "--config-file",
            ];
            let rest = if exe == "uv" {
                // uv [opts] run [opts] <command> / uv [opts] tool run <command>
                let pos = rest.iter().position(|a| a == "run")?;
                &rest[pos + 1..]
            } else {
                rest
            };
            let i = first_positional(rest, WITH_VALUE, &[])?;
            Some(strip_extension(file_name(&rest[i])).to_string())
        }
        "java" | "javaw" => {
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "-jar" => {
                        return rest
                            .get(i + 1)
                            .map(|j| strip_extension(file_name(j)).to_string());
                    }
                    "-m" | "--module" => return rest.get(i + 1).cloned(),
                    "-cp" | "-classpath" | "--class-path" | "-p" | "--module-path" => i += 2,
                    a if a.starts_with('-') => i += 1,
                    a => return a.rsplit('.').next().map(str::to_string),
                }
            }
            None
        }
        "dotnet" => {
            let i = first_positional(rest, &[], &[])?;
            let a = if rest[i] == "exec" {
                rest.get(i + 1)?
            } else {
                &rest[i]
            };
            a.to_lowercase()
                .ends_with(".dll")
                .then(|| strip_extension(file_name(a)).to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        split_command_line(s)
    }

    #[test]
    fn split_follows_windows_rules() {
        assert_eq!(
            args(
                r#""C:\Program Files\nodejs\\node.exe"  "C:\Program Files\nodejs\\node_modules\npm\bin\npx-cli.js" "-y" "@modelcontextprotocol/server-pdf" "--stdio""#
            ),
            [
                r"C:\Program Files\nodejs\\node.exe",
                r"C:\Program Files\nodejs\\node_modules\npm\bin\npx-cli.js",
                "-y",
                "@modelcontextprotocol/server-pdf",
                "--stdio"
            ]
        );
        // 引用符の前の \ の数による違い
        assert_eq!(args(r#"x a\\"b c" d"#), ["x", r"a\b c", "d"]);
        assert_eq!(args(r#"x a\"b"#), ["x", r#"a"b"#]);
        assert_eq!(args(r#"x "a""b""#), ["x", r#"a"b"#]);
        assert_eq!(args(r"x C:\a\ b"), ["x", r"C:\a\", "b"]);
        assert_eq!(args("   "), Vec::<String>::new());
        assert_eq!(args(r#""C:\a b\p.exe""#), [r"C:\a b\p.exe"]);
    }

    #[test]
    fn names_from_real_command_lines() {
        // 2026-12-15 に作者の PC で動いていたもの（ユーザー名は伏せた）
        let cases = [
            (
                r"D:\Dev\mail-hub-mcp\.venv\Scripts\python.exe D:\Dev\mail-hub-mcp\server.py",
                Some("mail-hub-mcp"),
            ),
            (
                r#""C:\Program Files\nodejs\\node.exe"  "C:\Program Files\nodejs\\node_modules\npm\bin\npx-cli.js" "-y" "@modelcontextprotocol/server-pdf" "--stdio""#,
                Some("@modelcontextprotocol/server-pdf"),
            ),
            (
                r#""node"   "C:\Users\u\AppData\Local\npm-cache\_npx\6583fba12287d067\node_modules\.bin\\..\@modelcontextprotocol\server-pdf\dist\index.js" --stdio"#,
                Some("@modelcontextprotocol/server-pdf"),
            ),
            (
                r#""E:\StabilityMatrix\Packages\ComfyUI\venv\Scripts\python.exe" -u E:\StabilityMatrix\Packages\ComfyUI\main.py --listen 127.0.0.1 --port 18888"#,
                Some("ComfyUI"),
            ),
            (
                r#""C:\Program Files\nodejs\node.exe" claudedocs/work/2026-11-21-technique-finish/browser-all.mjs 18776"#,
                Some("browser-all"),
            ),
            (
                r#"C:\Users\u\AppData\Roaming\Elgato\StreamDeck\NodeJS\20.20.2\node.exe  --no-global-search-paths C:\Users\u\AppData\Roaming\Elgato\StreamDeck\Plugins\com.elgato.volume.sdPlugin\bin\plugin.js -port 28196"#,
                Some("com.elgato.volume.sdPlugin"),
            ),
            (
                r#"C:\Users\u\AppData\Local\Programs\Python\Python312\Scripts\uv.exe --directory "C:\Users\u\AppData\Roaming\Claude\Claude Extensions\ant.dir.cursortouch.windows-mcp" run windows-mcp"#,
                Some("windows-mcp"),
            ),
            (
                r"C:\Users\u\AppData\Local\uv\cache\archive-v0\-AudFNf09H4d81Jy\Scripts\python.exe C:\Users\u\AppData\Local\uv\cache\archive-v0\-AudFNf09H4d81Jy\Scripts\blender-mcp",
                Some("blender-mcp"),
            ),
        ];
        for (cl, want) in cases {
            assert_eq!(display_name(cl).as_deref(), want, "{cl}");
        }
    }

    #[test]
    fn names_for_other_interpreters() {
        let cases = [
            ("python.exe -m http.server 8000", Some("http.server")),
            ("python.exe -c \"print(1)\"", None),
            ("python.exe -W ignore -X utf8 tool.py", Some("tool")),
            ("python.exe", None),
            (
                "uvx.exe --from git+x mcp-server-fetch",
                Some("mcp-server-fetch"),
            ),
            ("uv.exe pip list", None),
            ("node.exe -r dotenv/config dist/index.js", Some("index")),
            ("node.exe -e \"1\"", None),
            ("bun.exe run C:\\p\\worker.ts", Some("worker")),
            ("deno.exe run -A C:\\p\\src\\main.ts", Some("p")),
            (
                "java.exe -Xmx1g -jar C:\\x\\minecraft-server.jar nogui",
                Some("minecraft-server"),
            ),
            ("java.exe -cp a.jar com.example.Main", Some("Main")),
            ("dotnet.exe C:\\x\\Api.dll", Some("Api")),
            ("dotnet.exe watch", None),
            ("npx-cli-less.exe foo", None),
            (
                r#""C:\Program Files\nodejs\node.exe" "C:\Program Files\nodejs\node_modules\npm\bin\npx-cli.js" exec --yes @scope/pkg@1.2.3"#,
                Some("@scope/pkg"),
            ),
        ];
        for (cl, want) in cases {
            assert_eq!(display_name(cl).as_deref(), want, "{cl}");
        }
    }

    #[test]
    fn names_are_single_line_and_bounded() {
        assert_eq!(
            display_name("python.exe -m \"evil\r\nINFO fake log line\"").as_deref(),
            Some("evil  INFO fake log line")
        );
        let long = format!("python.exe {}.py", "a".repeat(200));
        let name = display_name(&long).unwrap();
        assert_eq!(name.chars().count(), 80);
        assert!(name.ends_with('…'));
        assert_eq!(one_line("\t x \u{7}", 10), "x");
        assert_eq!(display_name("python.exe -m \"\r\n\""), None);
    }

    #[test]
    fn script_name_edge_cases() {
        assert_eq!(script_name(r"C:\server.py").as_deref(), Some("server"));
        assert_eq!(
            script_name(r"C:\x\node_modules\left-pad\index.js").as_deref(),
            Some("left-pad")
        );
        assert_eq!(script_name(r"C:\x\node_modules\@a").as_deref(), None);
        assert_eq!(script_name("").as_deref(), None);
        assert_eq!(script_name(r"..\..\tool.v2.py").as_deref(), Some("tool.v2"));
        assert_eq!(strip_extension(".env"), ".env");
    }

    fn proc(pid: u32, ppid: u32, exe: &str, path: &str, cl: &str) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: ppid,
            session_id: Some(1),
            exe_name: exe.into(),
            exe_path: Some(path.into()),
            command_line: Some(cl.into()),
            has_visible_window: false,
            created: None,
        }
    }

    #[test]
    fn candidates_are_split_into_block_and_watch() {
        let delayed: HashSet<String> =
            [r"d:\dev\mail-hub-mcp\.venv\scripts\python.exe".to_string()].into();
        let interpreters = default_interpreters();
        let learned = HashSet::new();
        let rules = Rules {
            interpreters: &interpreters,
            include: &[],
            ignore: &[],
            learned: &learned,
            system_root: Some(r"C:\WINDOWS"),
            self_pid: 99,
            session_id: 1,
            delayed_paths: &delayed,
        };
        let mut visible = proc(7, 1, "python.exe", r"C:\py\python.exe", "python.exe gui.py");
        visible.has_visible_window = true;
        let mut other_session = proc(8, 1, "node.exe", r"C:\n\node.exe", "node.exe a.js");
        other_session.session_id = Some(0);
        let mut no_path = proc(9, 1, "node.exe", "", "node.exe b.js");
        no_path.exe_path = None;
        let procs = vec![
            proc(1, 0, "claude.exe", r"C:\c\claude.exe", "claude.exe"),
            proc(
                2,
                1,
                "python.exe",
                r"D:\Dev\mail-hub-mcp\.venv\Scripts\python.exe",
                r"D:\Dev\mail-hub-mcp\.venv\Scripts\python.exe D:\Dev\mail-hub-mcp\server.py",
            ),
            // venv の python.exe が起動した本体（親が止める段なので止める段になる）
            proc(
                6,
                2,
                "python.exe",
                r"C:\Python313\python.exe",
                r"C:\Python313\python.exe D:\Dev\mail-hub-mcp\server.py",
            ),
            proc(
                3,
                1,
                "NODE.EXE",
                r"C:\n\node.exe",
                "node.exe C:\\w\\watcher.js",
            ),
            proc(
                4,
                1,
                "python.exe",
                r"C:\Windows\py\python.exe",
                "python.exe sys.py",
            ),
            proc(5, 1, "notepad.exe", r"C:\n\notepad.exe", "notepad.exe"),
            proc(
                99,
                1,
                "python.exe",
                r"C:\self\python.exe",
                "python.exe self.py",
            ),
            visible,
            other_session,
            no_path,
        ];
        let found = find_candidates(&procs, &rules);
        // (pid, 段, 理由, 名前, 親の exe 名)
        type Row<'a> = (u32, Level, Why, Option<&'a str>, Option<&'a str>);
        let summary: Vec<Row<'_>> = found
            .iter()
            .map(|c| {
                (
                    c.pid,
                    c.level,
                    c.why,
                    c.name.as_deref(),
                    c.parent_name.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (
                    2,
                    Level::Block,
                    Why::Record,
                    Some("mail-hub-mcp"),
                    Some("claude.exe")
                ),
                (
                    6,
                    Level::Block,
                    Why::Child,
                    Some("mail-hub-mcp"),
                    Some("python.exe")
                ),
                (
                    3,
                    Level::Watch,
                    Why::Heuristic,
                    Some("watcher"),
                    Some("claude.exe")
                ),
            ]
        );
    }

    fn default_interpreters() -> Vec<String> {
        DEFAULT_INTERPRETERS.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn include_ignore_and_learned() {
        let interpreters = default_interpreters();
        let delayed: HashSet<String> = [r"c:\n\node.exe".to_string()].into();
        let learned: HashSet<String> =
            [r"c:\program files (x86)\steam\bin\cef\cef.win64\steamwebhelper.exe".to_string()]
                .into();
        let include = [Pattern::new("my-server.exe")];
        let ignore = [Pattern::new(r"C:\Users\*\StreamDeck\*")];
        let rules = Rules {
            interpreters: &interpreters,
            include: &include,
            ignore: &ignore,
            learned: &learned,
            system_root: Some(r"C:\WINDOWS"),
            self_pid: 99,
            session_id: 1,
            delayed_paths: &delayed,
        };
        let mut windowed = proc(
            1,
            0,
            "my-server.exe",
            r"D:\s\my-server.exe",
            "my-server.exe",
        );
        windowed.has_visible_window = true;
        let mut steam = proc(
            2,
            0,
            "steamwebhelper.exe",
            r"C:\Program Files (x86)\Steam\bin\cef\cef.win64\steamwebhelper.exe",
            "steamwebhelper.exe",
        );
        steam.has_visible_window = true;
        let procs = vec![
            windowed,
            steam,
            // 記録はあるが ignore に一致するので候補にしない
            proc(
                3,
                0,
                "node.exe",
                r"C:\Users\t\StreamDeck\node.exe",
                "node.exe plugin.js",
            ),
            proc(4, 0, "node.exe", r"C:\n\node.exe", "node.exe app.js"),
        ];
        let found: Vec<(u32, Level, Why)> = find_candidates(&procs, &rules)
            .iter()
            .map(|c| (c.pid, c.level, c.why))
            .collect();
        assert_eq!(
            found,
            [
                (1, Level::Block, Why::Include),
                (2, Level::Block, Why::Learned),
                (4, Level::Block, Why::Record),
            ]
        );
        assert!(rules.wants_details("STEAMWEBHELPER.EXE"));
        assert!(rules.wants_details("my-server.exe"));
        assert!(!rules.wants_details("notepad.exe"));
    }

    #[test]
    fn delayed_paths_from_events() {
        let xml = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/2026-12-15-stuck.xml"
        ))
        .unwrap();
        let events = crate::event::parse_events(&xml).unwrap();
        let paths = delayed_paths(&events);
        assert!(paths.contains(r"e:\stabilitymatrix\stabilitymatrix.exe"));
        assert!(paths.iter().any(|p| p.ends_with(r"\scripts\python.exe")));
        assert_eq!(paths.len(), 3);
    }
}
