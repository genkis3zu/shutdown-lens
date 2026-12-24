//! ShutdownLens：Windows のシャットダウンが止まる原因を知らせる。
//!
//! `unsafe` は `sys` の中だけで使う（クレート全体では禁止し、`sys` だけ許可する）。
//! 判定（`report`）と表示（`render`）は OS に触らない純粋関数にしてある。

#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]

pub mod cli;
pub mod config;
pub mod detect;
pub mod event;
pub mod eventlog;
pub mod guard;
pub mod history;
pub mod i18n;
pub mod icon;
pub mod instance;
pub mod logging;
pub mod notices;
pub mod paths;
pub mod render;
pub mod report;
pub mod reports;
pub mod status;
#[allow(unsafe_code)]
pub mod sys;
pub mod time;
pub mod tray;
