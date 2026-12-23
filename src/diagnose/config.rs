//! Diagnosis of one VPN configuration, on the Mother only.
//!
//! The test stages already tell where a connection stops. The extra checks
//! here narrow that down without the engine: name, path, port, TLS with the
//! configured server name, the WebSocket path, packet size. Results never
//! contain the server's address, the path or any credential.

use super::run::{self, Names, Path};
use super::{Report, Step, Verdict};
use crate::autopsy::{self, Confidence, Explanation, Layer};
use crate::domain::UnixMillis;
use crate::probes::{self, CheckOutcome, Options, Protocol, TargetSpec};
use crate::proxytest::{Env, Outcome, TestResult};
use crate::secrets::MasterKey;
use crate::storage::Db;
use crate::subs::parse::{Family, ProxyConfig, Security, Transport};
use rusqlite::{Connection, OptionalExtension};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the subscription says about its own validity.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Plan {
    pub used: Option<i64>,
    pub total: Option<i64>,
    pub expire_ms: Option<i64>,
}

impl Plan {
    /// The reason why the server refuses this user, if the plan has one.
    pub fn over(&self, now: i64) -> Option<&'static str> {
        if self.expire_ms.is_some_and(|t| t > 0 && t <= now) {
            Some("vpn_expired")
        } else if self
            .total
            .is_some_and(|t| t > 0 && self.used.is_some_and(|u| u >= t))
        {
            Some("vpn_quota")
        } else {
            None
        }
    }
}

/// Likely cause of a failed test from its outcome and reason.
pub fn why(outcome: &str, reason: &str) -> (&'static str, Confidence) {
    use Confidence::*;
    let has = |s: &str| reason.contains(s);
    match outcome {
        "resolve_failed" if has("policy") => ("unknown", Low),
        "resolve_failed" => ("vpn_server_name", High),
        "transport_failed" if has("refused") || has("port is closed") => ("vpn_port_closed", High),
        "transport_failed" if has("unreachable") => ("no_route", High),
        "transport_failed" if has("QUIC") || has("UDP") => ("vpn_udp_silent", Medium),
        "transport_failed" => ("vpn_server_down", Medium),
        "handshake_failed" if has("QUIC TLS") => ("vpn_tls", High),
        "handshake_failed" if has("authentication rejected") => ("vpn_auth", High),
        "handshake_failed" if has("handshake response") => ("vpn_udp_silent", Medium),
        "handshake_failed" if has("auth") => ("vpn_auth", Medium),
        "handshake_failed" => ("vpn_handshake", Medium),
        "traffic_failed" => ("vpn_no_traffic", Medium),
        _ => ("unknown", Low),
    }
}

const LAYERS: [&str; 5] = [
    "Server name",
    "Connection to the server",
    "VPN sign-in",
    "Traffic through the tunnel",
    "Destination",
];

fn layers(outcome: &str) -> Vec<Layer> {
    let bad = match outcome {
        "resolve_failed" => 0,
        "transport_failed" => 1,
        "handshake_failed" => 2,
        "traffic_failed" => 3,
        "verified" => 9,
        _ => return Vec::new(),
    };
    LAYERS
        .iter()
        .enumerate()
        .map(|(i, n)| Layer {
            name: (*n).into(),
            state: match i.cmp(&bad) {
                std::cmp::Ordering::Less => "ok",
                std::cmp::Ordering::Equal => "failed",
                std::cmp::Ordering::Greater => "not_reached",
            }
            .into(),
        })
        .collect()
}

/// Explain stored results of one configuration, without any new traffic.
pub fn explain(
    c: &Connection,
    id: &str,
    outcome: &str,
    reason: &str,
    plan: Plan,
    now: i64,
) -> rusqlite::Result<Explanation> {
    let (code, conf) = why(outcome, reason);
    let mut e = Explanation {
        component: "VPN configuration".into(),
        layers: layers(outcome),
        ..Default::default()
    };
    autopsy::set(&mut e, code, conf);
    if !reason.is_empty() {
        e.evidence.push(format!("Last test: {reason}"));
    }
    // An expired plan explains a refusal, not an unreachable server.
    if let Some(p) = plan
        .over(now)
        .filter(|_| matches!(outcome, "handshake_failed" | "traffic_failed"))
    {
        autopsy::set(&mut e, p, Confidence::High);
        e.evidence.push(
            if p == "vpn_expired" {
                "The subscription reports that its validity has ended"
            } else {
                "The subscription reports that its traffic is used up"
            }
            .into(),
        );
    }
    let (up, down) = siblings(c, id, now)?;
    if up + down > 0 {
        e.evidence.push(format!(
            "{up} of {} other configurations on the same server work",
            up + down
        ));
    }
    if up > 0 && matches!(e.cause.as_str(), "vpn_server_down" | "vpn_handshake") {
        // The machine is up, so this port or this user is the problem.
        let code = if e.cause == "vpn_handshake" {
            "vpn_auth"
        } else {
            "vpn_port_closed"
        };
        autopsy::set(&mut e, code, Confidence::Medium);
    }
    if e.cause == "vpn_no_traffic" {
        e.alternatives.push("The server closes the tunnel of an unknown or disabled user; VLESS, Trojan and VMess do not report this separately".into());
    }
    e.steps = autopsy::steps(&e.cause);
    Ok(e)
}

/// Newest known results of the other configurations on the same server:
/// how many work and how many fail.
fn siblings(c: &Connection, id: &str, now: i64) -> rusqlite::Result<(usize, usize)> {
    let v: Vec<String> = c
        .prepare_cached(
            "SELECT (SELECT outcome FROM config_tests t WHERE t.config_id = o.id AND ts_ms > ?2 ORDER BY ts_ms DESC LIMIT 1)
             FROM sub_configs me JOIN sub_configs o ON o.sub_id = me.sub_id AND o.server_group = me.server_group AND o.id != me.id
             WHERE me.id = ?1 AND o.removed_ms IS NULL",
        )?
        .query_map(rusqlite::params![id, now - 7_200_000], |r| r.get::<_, Option<String>>(0))?
        .filter_map(Result::transpose)
        .collect::<Result<_, _>>()?;
    let up = v.iter().filter(|o| *o == "verified").count();
    let down = v.iter().filter(|o| o.ends_with("_failed")).count();
    Ok((up, down))
}

/// Everything the active part needs; loaded before it starts.
pub struct Subject {
    pub name: String,
    pub config: ProxyConfig,
    pub env: Env,
    /// Cause of an open quality incident: "vpn_slow" or "unstable".
    pub trouble: Option<String>,
}

/// The TLS handshake with the configured server name, without the engine.
async fn tls(s: &Subject, sni: &str, step: &mut Step) -> bool {
    let spec = TargetSpec {
        protocol: Protocol::Tls,
        host: s.config.server.clone(),
        port: Some(s.config.port),
        path: None,
        expect: None,
        timeout: Duration::from_secs(8),
        options: Options {
            sni: Some(sni.into()),
            ..Default::default()
        },
    };
    let lax = matches!(
        s.config.security,
        Security::Reality { .. } | Security::Tls { insecure: true, .. }
    );
    let r = probes::check(&spec, family(s)).await;
    let reason = r.reason.unwrap_or("");
    let ok = r.outcome == CheckOutcome::Ok || (lax && reason.starts_with("cert_"));
    step.title = "TLS with the configured server name".into();
    step.verdict = if ok { Verdict::Good } else { Verdict::Bad };
    step.summary = if ok {
        "The server completes TLS with the configured server name.".into()
    } else {
        format!(
            "TLS with the configured server name fails: {}.",
            reason.replace('_', " ")
        )
    };
    ok
}

fn family(s: &Subject) -> probes::Family {
    if s.config.server.contains(':') {
        probes::Family::V6
    } else {
        probes::Family::V4
    }
}

/// Ask the web server for the WebSocket path. Its handler refuses a plain
/// request with "400" or "426"; a wrong path is "404".
async fn ws_path(s: &Subject, path: &str, with_tls: bool) -> Option<(Step, bool)> {
    let spec = TargetSpec {
        protocol: if with_tls {
            Protocol::Https
        } else {
            Protocol::Http
        },
        host: s.config.server.clone(),
        port: Some(s.config.port),
        path: Some(path.split('?').next().unwrap_or("/").into()),
        expect: Some("400,426".into()),
        timeout: Duration::from_secs(8),
        options: Options::default(),
    };
    let r = probes::check(&spec, family(s)).await;
    let status = r.facts.iter().find(|f| f.0 == "status")?.1 as u16;
    let (known, summary) = match status {
        400 | 426 => (
            true,
            format!("The WebSocket path of this configuration exists (HTTP {status})."),
        ),
        404 => (
            false,
            "The web server does not know the WebSocket path of this configuration (HTTP 404)."
                .into(),
        ),
        _ => return None,
    };
    Some((
        Step {
            title: "WebSocket path".into(),
            verdict: if known { Verdict::Good } else { Verdict::Bad },
            summary,
            ..Default::default()
        },
        known,
    ))
}

/// Narrow down the newest test result `r`. `explanation` comes from
/// [`explain`]; its cause changes only on evidence.
pub async fn diagnose(s: &Subject, r: &TestResult, explanation: Explanation) -> Report {
    let mut rep = Report {
        verdict: Verdict::Bad,
        explanation,
        ..Default::default()
    };
    rep.explanation.component = s.name.clone();
    rep.problem = match r.outcome {
        Outcome::Verified => "The configuration works now.".into(),
        Outcome::Waiting | Outcome::Inconclusive | Outcome::Unsupported => {
            rep.verdict = Verdict::Unknown;
            format!("The configuration could not be judged: {}.", r.reason)
        }
        _ => "The configuration does not work.".to_string(),
    };
    if rep.verdict == Verdict::Unknown {
        autopsy::set(&mut rep.explanation, "unknown", Confidence::Low);
        rep.explanation.steps.clear();
        return rep;
    }
    let server = s.config.server.clone();
    let ip = match crate::proxytest::resolve(&server, s.config.port, &s.env).await {
        Ok(a) => a[0].ip(),
        Err(_) => {
            if server.parse::<std::net::IpAddr>().is_err() {
                let (step, names) = run::dns(&server, family(s), None).await;
                rep.add(step.hide(&[&server]));
                if names == Names::HereFails {
                    autopsy::set(&mut rep.explanation, "resolver_here", Confidence::High);
                }
            }
            rep.explanation.steps = autopsy::steps(&rep.explanation.cause);
            return rep;
        }
    };
    let ip_text = ip.to_string();
    let hide = [ip_text.as_str(), server.as_str()];
    if r.outcome == Outcome::Verified {
        rep.verdict = Verdict::Good;
        rep.explanation = Explanation {
            component: s.name.clone(),
            layers: layers("verified"),
            ..Default::default()
        };
        if let Some(ms) = r.timings.request_ms {
            rep.explanation.evidence.push(format!(
                "Traffic passes the tunnel; one request takes {ms:.0} ms"
            ));
        }
        if let Some(t) = &s.trouble {
            rep.verdict = Verdict::Warning;
            let (code, text) = if t == "vpn_slow" {
                (
                    "vpn_slow",
                    "The configuration works, but slower than usual.",
                )
            } else {
                (
                    "unstable",
                    "The configuration works now, but failed repeatedly before.",
                )
            };
            rep.problem = text.into();
            autopsy::set(&mut rep.explanation, code, Confidence::Medium);
            let (step, path) = run::route(ip, 10).await;
            rep.add(step.hide(&hide));
            if matches!(path, Path::Open(l) if l >= 10.0) {
                autopsy::set(&mut rep.explanation, "loss_single", Confidence::Medium);
            }
        }
        rep.explanation.steps = autopsy::steps(&rep.explanation.cause);
        return rep;
    }
    let cause = rep.explanation.cause.clone();
    match cause.as_str() {
        "vpn_server_down" | "vpn_udp_silent" | "no_route" => {
            let (step, path) = run::route(ip, 6).await;
            rep.add(step.hide(&hide));
            let e = &mut rep.explanation;
            match path {
                Path::Refused => autopsy::set(e, "no_route", Confidence::High),
                Path::Open(l) if cause == "vpn_server_down" && l < 50.0 => {
                    autopsy::set(e, "port_filtered", Confidence::Medium);
                }
                Path::Silent if cause == "vpn_udp_silent" => {
                    e.alternatives
                        .push("The server itself is off; it does not answer ping either".into());
                }
                _ => {}
            }
            if s.config.family == Family::Wireguard {
                rep.explanation.alternatives.push(
                    "WireGuard never answers a wrong key, so wrong keys and a filtered port look the same".into(),
                );
            }
        }
        "vpn_handshake" | "vpn_auth" => {
            let mut step = Step::default();
            let sni = match &s.config.security {
                Security::Tls { sni, .. } => Some(sni.clone().unwrap_or_else(|| server.clone())),
                Security::Reality { sni, .. } => Some(sni.clone()),
                Security::None => None,
            };
            let secure = sni.is_some();
            let mut blamed = false;
            if let Some(sni) = sni.filter(|_| !matches!(s.config.transport, Transport::Quic)) {
                let ok = tls(s, &sni, &mut step).await;
                rep.add(step.hide(&[&ip_text, &server, &sni]));
                if !ok {
                    autopsy::set(&mut rep.explanation, "vpn_tls", Confidence::High);
                    blamed = true;
                }
            }
            if let Transport::Ws { path, host } = &s.config.transport
                && !blamed
                && host.as_ref().is_none_or(|h| *h == server)
                && let Some((step, known)) = ws_path(s, path, secure).await
            {
                rep.add(step);
                if !known {
                    autopsy::set(&mut rep.explanation, "vpn_transport", Confidence::High);
                    blamed = true;
                }
            }
            if !blamed && cause == "vpn_handshake" && secure {
                // TCP, TLS and the path are fine: only the VPN layer is left.
                autopsy::set(&mut rep.explanation, "vpn_auth", Confidence::Medium);
                rep.explanation.alternatives.push(
                    "The VPN server accepts the user but cannot reach the test destination".into(),
                );
            }
            if matches!(s.config.security, Security::Reality { .. }) && !blamed {
                rep.explanation.evidence.push(
                    "REALITY passes unknown clients on to the site it imitates, so TLS succeeds even when the key or short ID is wrong".into(),
                );
            }
        }
        "vpn_no_traffic" => {
            let (step, hole) = run::mtu(ip).await;
            if step.verdict != Verdict::Unknown {
                rep.add(step.hide(&hide));
            }
            if hole {
                autopsy::set(&mut rep.explanation, "packet_size", Confidence::Medium);
            }
        }
        _ => {}
    }
    rep.explanation.steps = autopsy::steps(&rep.explanation.cause);
    rep
}

/// Test the configuration again and explain what fails.
pub async fn run(db: Arc<Mutex<Db>>, key: Arc<MasterKey>, id: String) -> Report {
    let Some(r) = crate::subs::test_now(&db, &key, &id).await else {
        return Report {
            problem: "The stored configuration cannot be opened.".into(),
            ..Default::default()
        };
    };
    let load = {
        let (id, outcome, reason) = (id.clone(), r.outcome.as_str(), r.reason.clone());
        move || -> rusqlite::Result<Option<(Subject, Explanation)>> {
            let g = db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let c = g.connection();
            let Some(row) = crate::subs::configs(c, None, false)?
                .into_iter()
                .find(|r| r.id == id)
            else {
                return Ok(None);
            };
            let Some(config) = crate::subs::config_material(&g, &key, &row) else {
                return Ok(None);
            };
            let trouble: Option<String> = c
                .query_row(
                    "SELECT explanation ->> 'cause' FROM incidents WHERE rule = 'config_degraded' AND state = 'open' AND substr(key, -16) = ?1",
                    [&row.id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            let plan = crate::subs::list(c)?
                .iter()
                .find(|x| x.id == row.sub_id)
                .map(crate::subs::Subscription::plan)
                .unwrap_or_default();
            let e = explain(c, &row.id, outcome, &reason, plan, UnixMillis::now().0)?;
            let s = Subject {
                name: row.label,
                config,
                env: crate::subs::env_from(c),
                trouble,
            };
            Ok(Some((s, e)))
        }
    };
    match tokio::task::spawn_blocking(load).await {
        Ok(Ok(Some((s, e)))) => diagnose(&s, &r, e).await,
        _ => Report {
            problem: "The stored configuration cannot be opened.".into(),
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_report_never_contains_a_secret() {
        // A listener that ends every connection: name, path, TLS and the
        // WebSocket path are all measured and fail.
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { while l.accept().await.is_ok() {} });
        const ID: &str = "5b1e7c1a-0000-4000-8000-00c0ffee0001";
        let mut env = Env::system(None);
        env.allow_private = vec!["127.0.0.0/8".parse().unwrap()];
        let mut measured = 0;
        for (link, cause) in [
            (
                format!(
                    "vless://{ID}@127.0.0.1:{port}?type=ws&security=tls&sni=canary-sni.example&path=%2Fcanary-path#Office"
                ),
                "vpn_handshake",
            ),
            (
                format!("vless://{ID}@127.0.0.1:{port}?type=ws&path=%2Fcanary-path#Office"),
                "vpn_handshake",
            ),
            (
                format!("trojan://canary-password@127.0.0.1:{port}?sni=canary-sni.example#Office"),
                "vpn_auth",
            ),
            (
                format!(
                    "trojan://canary-password@canary-host.invalid:{port}?sni=canary-sni.example#Office"
                ),
                "vpn_server_name",
            ),
        ] {
            let s = Subject {
                name: "Office".into(),
                config: crate::subs::parse::parse_uri(&link).unwrap(),
                env: env.clone(),
                trouble: None,
            };
            let mut e = Explanation::default();
            autopsy::set(&mut e, cause, Confidence::Medium);
            let r = TestResult {
                outcome: Outcome::HandshakeFailed,
                stage: 2,
                reason: "the server closed the connection".into(),
                timings: Default::default(),
                cert_unverified: false,
                engine: String::new(),
                bound: None,
            };
            let rep = diagnose(&s, &r, e).await;
            measured += rep.steps.len();
            let text = serde_json::to_string(&rep).unwrap();
            for secret in [ID, "canary", "127.0.0.1", &port.to_string()] {
                assert!(!text.contains(secret), "{secret} is in {text}");
            }
        }
        assert!(measured >= 3, "only {measured} steps ran");
    }

    #[test]
    fn reasons_of_the_engines_lead_to_causes() {
        for (outcome, reason, code) in [
            (
                "resolve_failed",
                "the server name does not resolve",
                "vpn_server_name",
            ),
            (
                "transport_failed",
                "TCP connect timed out",
                "vpn_server_down",
            ),
            (
                "transport_failed",
                "TCP connect failed: connection refused",
                "vpn_port_closed",
            ),
            (
                "transport_failed",
                "the endpoint port is closed (ICMP port unreachable)",
                "vpn_port_closed",
            ),
            (
                "transport_failed",
                "TCP connect failed: network unreachable",
                "no_route",
            ),
            (
                "transport_failed",
                "QUIC connection timed out (UDP blocked or server down)",
                "vpn_udp_silent",
            ),
            (
                "handshake_failed",
                "no authenticated handshake response (wrong keys, blocked UDP or server down)",
                "vpn_udp_silent",
            ),
            (
                "handshake_failed",
                "QUIC TLS failed: invalid certificate",
                "vpn_tls",
            ),
            (
                "handshake_failed",
                "authentication rejected (HTTP 404)",
                "vpn_auth",
            ),
            (
                "handshake_failed",
                "the tunnel could not be established or could not reach the destination (worker reply 1)",
                "vpn_handshake",
            ),
            (
                "traffic_failed",
                "TLS to the destination through the tunnel failed: tls_handshake_failed",
                "vpn_no_traffic",
            ),
            (
                "inconclusive",
                "engine did not open its local inbound",
                "unknown",
            ),
        ] {
            assert_eq!(why(outcome, reason).0, code, "{reason}");
            assert!(
                autopsy::cause_text(code, false).is_some()
                    && autopsy::cause_text(code, true).is_some()
            );
        }
    }

    #[test]
    fn plans_end_by_time_or_traffic() {
        let p = |used, total, expire_ms| {
            Plan {
                used,
                total,
                expire_ms,
            }
            .over(1_000)
        };
        assert_eq!(p(Some(5), Some(10), Some(2_000)), None);
        assert_eq!(p(Some(10), Some(10), None), Some("vpn_quota"));
        assert_eq!(p(None, None, Some(900)), Some("vpn_expired"));
        // Zero means unlimited in these headers.
        assert_eq!(p(Some(10), Some(0), Some(0)), None);
    }
}
