//! IVM — Intelligent VPN Monitor.
//!
//! Copyright (C) 2026 the IVM authors.
//! Licensed under the GNU Affero General Public License v3.0 only.

pub mod app;
pub mod cli;
pub mod config;
pub mod domain;
pub mod linux;
pub mod logging;
pub mod redact;
pub mod runtime;
pub mod secrets;
pub mod storage;

#[cfg(feature = "test-hooks")]
pub mod test_hooks;
