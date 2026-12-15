//! OS の表示言語。

use windows::Win32::Globalization::GetUserDefaultUILanguage;

use crate::i18n::Lang;

/// 日本語（プライマリ言語 0x11）なら日本語、それ以外は英語。
pub fn ui_lang() -> Lang {
    // SAFETY: 引数なし、失敗しない。
    let langid = unsafe { GetUserDefaultUILanguage() };
    if langid & 0x3FF == 0x11 {
        Lang::Ja
    } else {
        Lang::En
    }
}
