//! Parsel: Windows 11 için masaüstü düzenleyici.
#![deny(unreachable_patterns, non_snake_case, unused_variables)]
pub mod cli;
pub mod commands;
pub mod config;
pub mod core;
pub mod desktop;
pub mod i18n;
mod i18n_en;
pub mod update;
pub mod util;

#[cfg(any(windows, wincheck))]
pub mod win;
#[cfg(any(windows, wincheck))]
pub mod ui;
pub use cli::cli_main;
