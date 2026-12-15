//! 二重に起動したときの入れ替えの判断と、版の比較（SPEC 4.8）。純粋関数。
//!
//! 常駐のウィンドウは版を数（`version_code`）で答える。0.3 以前は答えないので 0 が返る。

/// 答えの先頭に立てる印（0.0.0 でも 0 にならないように）。
const MARK: u32 = 1 << 24;

/// 版（`major.minor.patch`）を比べられる数にする。各部分は 0〜255。
/// `-beta` などの後ろの部分は無視する。読めなければ `None`。
pub fn version_code(version: &str) -> Option<u32> {
    let core = version.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let mut next = || parts.next()?.trim().parse::<u8>().ok().map(u32::from);
    let (major, minor, patch) = (next()?, next()?, next()?);
    if parts.next().is_some() {
        return None;
    }
    Some(MARK | (major << 16) | (minor << 8) | patch)
}

/// `version_code` の逆。印がなければ（ShutdownLens の答えでなければ）`None`。
pub fn version_text(code: u32) -> Option<String> {
    if code >> 24 != MARK >> 24 {
        return None;
    }
    Some(format!(
        "{}.{}.{}",
        (code >> 16) & 0xFF,
        (code >> 8) & 0xFF,
        code & 0xFF
    ))
}

/// すでに常駐が動いていたときにすること。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takeover {
    /// 動いている方に終了を頼み、入れ替わる
    Replace,
    /// 自分は終了し、動いている方に知らせる（同じ版か、向こうが新しい）
    Defer,
    /// 何もせずに終了する（答えがない、答えが読めない）
    GiveUp,
}

/// 動いている常駐の答え（`None` は時間切れなど）と自分の版から、することを決める。
pub fn decide(answer: Option<u32>, ours: u32) -> Takeover {
    match answer {
        None => Takeover::GiveUp,
        // 0.3 以前は版を答えない
        Some(0) => Takeover::Replace,
        Some(v) if version_text(v).is_none() => Takeover::GiveUp,
        Some(v) if v < ours => Takeover::Replace,
        Some(_) => Takeover::Defer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_code_orders_versions() {
        let v = |s| version_code(s).unwrap();
        assert!(v("0.3.0") < v("0.4.0"));
        assert!(v("0.4.0") < v("0.4.1"));
        assert!(v("0.9.9") < v("1.0.0"));
        assert!(v("0.4.0") < v("0.10.0"));
        assert_eq!(v("0.4.0"), v("0.4.0-beta.1"));
        assert_ne!(v("0.0.0"), 0);
    }

    #[test]
    fn version_code_rejects_bad_input() {
        for s in ["", "1", "1.2", "1.2.3.4", "a.b.c", "256.0.0", "1..2"] {
            assert_eq!(version_code(s), None, "{s}");
        }
    }

    #[test]
    fn version_text_round_trips() {
        for s in ["0.0.0", "0.4.0", "1.2.3", "255.255.255"] {
            assert_eq!(version_text(version_code(s).unwrap()).as_deref(), Some(s));
        }
        assert_eq!(version_text(0), None);
        assert_eq!(version_text(0x0201_0000), None);
    }

    #[test]
    fn decide_replaces_older_and_defers_to_same_or_newer() {
        let ours = version_code("0.4.0").unwrap();
        let v = |s| version_code(s);
        assert_eq!(decide(Some(0), ours), Takeover::Replace);
        assert_eq!(decide(v("0.3.9"), ours), Takeover::Replace);
        assert_eq!(decide(v("0.4.0"), ours), Takeover::Defer);
        assert_eq!(decide(v("0.5.0"), ours), Takeover::Defer);
        assert_eq!(decide(None, ours), Takeover::GiveUp);
        // 印のない数（ShutdownLens の答えではない）には手を出さない
        assert_eq!(decide(Some(12345), ours), Takeover::GiveUp);
    }
}
