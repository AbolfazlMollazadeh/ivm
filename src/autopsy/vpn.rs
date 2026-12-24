//! Why a VPN configuration fails, from its stored tests.

use super::{Confidence, Explanation};
use rusqlite::Connection;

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
        ..Default::default()
    };
    super::set(&mut e, code, conf);
    if !reason.is_empty() {
        e.evidence.push(format!("Last test: {reason}"));
    }
    // An expired plan explains a refusal, not an unreachable server.
    if let Some(p) = plan
        .over(now)
        .filter(|_| matches!(outcome, "handshake_failed" | "traffic_failed"))
    {
        super::set(&mut e, p, Confidence::High);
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
        super::set(&mut e, code, Confidence::Medium);
    }
    e.steps = super::steps(&e.cause);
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

#[cfg(test)]
mod tests {
    use super::*;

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
                crate::autopsy::cause_text(code, false).is_some()
                    && crate::autopsy::cause_text(code, true).is_some()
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
