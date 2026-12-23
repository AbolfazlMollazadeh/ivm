//! IVM — Intelligent VPN Monitor.
//!
//! Copyright (C) 2026 the IVM authors.
//! Licensed under the GNU Affero General Public License v3.0 only.

pub mod access;
pub mod acme;
pub mod agents;
pub mod analysis;
pub mod app;
pub mod auth;
pub mod autopsy;
pub mod backup;
pub mod bench;
pub mod checks;
pub mod cli;
pub mod cli_i18n;
pub mod config;
pub mod console;
pub mod diagnose;
pub mod domain;
pub mod geoip;
pub mod history;
pub mod incidents;
pub mod jobs;
pub mod linux;
pub mod logging;
pub mod menu;
pub mod netdetect;
pub mod node;
pub mod ops;
pub mod panels;
pub mod pem;
pub mod probes;
pub mod provision;
pub mod proxytest;
pub mod quality;
pub mod redact;
pub mod runtime;
pub mod secrets;
pub mod settings;
pub mod storage;
pub mod subs;
pub mod targets;
pub mod telegram;
pub mod tls;
pub mod tui;
pub mod web;
pub mod webpanel;

#[cfg(feature = "test-hooks")]
pub mod test_hooks;
