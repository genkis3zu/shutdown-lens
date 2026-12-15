//! コマンドラインから起動されたとき、親のコンソールに出力をつなぐ。
//!
//! exe は常駐用にウィンドウズ サブシステムで作るので、コンソールを自分では持たない。

use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

/// 親プロセスのコンソールにつなぐ。親がコンソールを持たなければ何もしない。
pub fn attach_parent() -> bool {
    // SAFETY: 引数は定数のみ。失敗してもプロセスの状態は変わらない。
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok()
}
