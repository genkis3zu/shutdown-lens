//! 起動時に知らせることの順番待ち（純粋関数）。
//!
//! トレイ通知は一度に 1 件しか出せないので、複数あるときは間を空けて 1 件ずつ出す。
//! 「知らせ済み」の記録は、`show_next` が返したもの（実際に出せたもの）だけに付ける。

/// 何についての知らせか。並び順がそのまま出す順番になる。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Subject {
    /// 前回のシャットダウンの問題
    Report,
    /// 設定の誤り（ユーザー名を伏せたエラー文）
    ConfigError(String),
    /// 古い常駐と入れ替わった
    Replaced,
    /// 学習リストの新しい候補（exe のパス）
    Proposals(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub subject: Subject,
    pub title: String,
    pub body: String,
    pub warning: bool,
}

/// まだ出していない知らせ。
#[derive(Debug, Default)]
pub struct NoticeQueue {
    waiting: Vec<Notice>,
}

impl NoticeQueue {
    pub fn push(&mut self, notice: Notice) {
        self.waiting.push(notice);
        self.waiting.sort_by(|a, b| a.subject.cmp(&b.subject));
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// 次の 1 件を `show` で出し、出せたらそれを返す。出せなければ残しておく。
    /// `obsolete` が true のもの（ほかで知らせた等）は、出さずに捨てる。
    pub fn show_next(
        &mut self,
        obsolete: impl Fn(&Subject) -> bool,
        show: impl FnOnce(&Notice) -> bool,
    ) -> Option<Notice> {
        self.waiting.retain(|n| !obsolete(&n.subject));
        if !show(self.waiting.first()?) {
            return None;
        }
        Some(self.waiting.remove(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(subject: Subject) -> Notice {
        Notice {
            title: format!("{subject:?}"),
            body: String::new(),
            warning: false,
            subject,
        }
    }

    fn config_error() -> Subject {
        Subject::ConfigError("line 3".into())
    }

    fn proposals() -> Subject {
        Subject::Proposals(vec![r"c:\a\b.exe".into()])
    }

    fn queue(subjects: impl IntoIterator<Item = Subject>) -> NoticeQueue {
        let mut q = NoticeQueue::default();
        for s in subjects {
            q.push(notice(s));
        }
        q
    }

    #[test]
    fn every_notice_is_shown_in_order() {
        let mut q = queue([
            Subject::Replaced,
            proposals(),
            config_error(),
            Subject::Report,
        ]);
        let mut shown = Vec::new();
        while let Some(n) = q.show_next(|_| false, |_| true) {
            shown.push(n.subject);
        }
        assert_eq!(
            shown,
            [
                Subject::Report,
                config_error(),
                Subject::Replaced,
                proposals()
            ]
        );
        assert!(q.is_empty());
    }

    #[test]
    fn a_notice_that_could_not_be_shown_is_kept() {
        let mut q = queue([config_error()]);
        assert_eq!(q.show_next(|_| false, |_| false), None);
        assert!(!q.is_empty());
        let n = q.show_next(|_| false, |_| true).unwrap();
        assert_eq!(n.subject, config_error());
    }

    #[test]
    fn obsolete_notices_are_dropped_without_showing() {
        let mut q = queue([config_error(), proposals()]);
        let n = q
            .show_next(|s| matches!(s, Subject::ConfigError(_)), |_| true)
            .unwrap();
        assert_eq!(n.subject, proposals());
        assert!(q.is_empty());

        // 残りがすべて不要なら、何も出さずに空になる
        let mut q = queue([config_error()]);
        assert_eq!(q.show_next(|_| true, |_| panic!("出さない")), None);
        assert!(q.is_empty());
    }
}
