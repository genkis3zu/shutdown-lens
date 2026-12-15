//! ShutdownLens：Windows のシャットダウンが止まる原因を知らせる。
//!
//! `unsafe` は `sys` の中だけで使う（クレート全体では禁止し、`sys` だけ許可する）。

#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]

pub mod event;
pub mod report;
pub mod time;
