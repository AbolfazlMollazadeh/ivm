//! DNS monitors over UDP/TCP, TLS, HTTPS and QUIC. All of them ask one real
//! question and accept only the answer to that question.

use super::{Ctx, Done, Fail, Family, TargetSpec, dns, http, ms, secure};
use std::net::{IpAddr, SocketAddr};
use std::time::Instant;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

struct Question {
    name: String,
    qtype: u16,
}

impl Question {
    fn of(name: &str, spec: &TargetSpec, family: Family) -> Self {
        let qtype = spec
            .options
            .record
            .as_deref()
            .and_then(dns::type_code)
            .unwrap_or(if family == Family::V4 {
                dns::TYPE_A
            } else {
                dns::TYPE_AAAA
            });
        Self {
            name: name.into(),
            qtype,
        }
    }
    /// DoH, DoT and DoQ name the server; the question is separate.
    fn encrypted(spec: &TargetSpec, family: Family) -> Self {
        Self::of(
            spec.options.query.as_deref().unwrap_or("example.com"),
            spec,
            family,
        )
    }
    fn encode(&self, id: u16) -> Result<Vec<u8>, Fail> {
        dns::encode_query(id, &self.name, self.qtype).map_err(|w| Fail::unknown("query", w))
    }
    fn type_name(&self) -> &'static str {
        dns::TYPES
            .iter()
            .find(|t| t.1 == self.qtype)
            .map_or("record", |t| t.0)
    }

    /// Judge the answer. `via` names the resolver in the detail.
    fn judge(
        &self,
        spec: &TargetSpec,
        r: &dns::Response,
        took: f64,
        via: &str,
    ) -> Result<Done, Fail> {
        let shown: Vec<String> = r
            .records
            .iter()
            .filter(|x| x.rtype == self.qtype)
            .map(|x| x.text.clone())
            .collect();
        let list = shown.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        let detail = format!(
            "{via}, {} {}: {}",
            self.name,
            self.type_name(),
            if r.rcode != 0 {
                dns::rcode_name(r.rcode).to_string()
            } else if shown.is_empty() {
                "no records".into()
            } else {
                format!("{} records ({list})", shown.len())
            }
        );
        let fail = |why| Err(Fail::new("query", why).after(took).detail(detail.clone()));
        if !r.answers(&self.name, self.qtype) {
            return fail("wrong_answer");
        }
        let want: Vec<&str> = spec
            .expect
            .as_deref()
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .collect();
        // An operator may expect that a name does not exist.
        if want
            .iter()
            .any(|w| w.eq_ignore_ascii_case(dns::rcode_name(r.rcode)))
        {
            return super::done("query", took, detail);
        }
        match r.rcode {
            0 => {}
            2 => return fail("servfail"),
            3 => return fail("nxdomain"),
            5 => return fail("refused_query"),
            _ => return fail("rcode_error"),
        }
        if shown.is_empty() {
            return fail("no_answer");
        }
        let same = |w: &str, v: &str| match (w.parse::<IpAddr>(), v.parse::<IpAddr>()) {
            (Ok(a), Ok(b)) => a == b,
            _ => v
                .trim_end_matches('.')
                .eq_ignore_ascii_case(w.trim_end_matches('.')),
        };
        if !want.is_empty() && !want.iter().any(|w| shown.iter().any(|v| same(w, v))) {
            return fail("unexpected_answer");
        }
        super::done("query", took, detail)
    }
}

fn malformed() -> Fail {
    Fail::new("query", "malformed_response")
}

/// One length-prefixed message (TCP, TLS and QUIC framing).
async fn framed<S: AsyncRead + AsyncWrite + Unpin>(
    cx: &Ctx,
    s: &mut S,
    query: &[u8],
) -> Result<Vec<u8>, Fail> {
    let mut m = (query.len() as u16).to_be_bytes().to_vec();
    m.extend_from_slice(query);
    let io = async {
        s.write_all(&m).await?;
        s.flush().await?;
        read_framed(s).await
    };
    cx.within(Fail::new("query", "no_response"), io)
        .await?
        .map_err(|e| {
            Fail::new(
                "query",
                match super::classify_connect(&e) {
                    "connect_error" => "closed_early",
                    r => r,
                },
            )
        })
}

async fn read_framed<R: AsyncRead + Unpin>(r: &mut R) -> std::io::Result<Vec<u8>> {
    let n = r.read_u16().await?;
    let mut b = vec![0u8; usize::from(n)];
    r.read_exact(&mut b).await?;
    Ok(b)
}

async fn over_tcp(cx: &mut Ctx, server: SocketAddr, query: &[u8]) -> Result<Vec<u8>, Fail> {
    let (mut s, _) = cx.connect(&server.ip().to_string(), server.port()).await?;
    framed(cx, &mut s, query).await
}

/// UDP with one repeat, and TCP when the answer does not fit.
pub(super) async fn plain(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    // Resolver: explicit IP in the host form "name@resolver" or the system
    // resolver from /etc/resolv.conf.
    let (name, resolver) = match spec.host.split_once('@') {
        Some((n, r)) => (n, r.parse::<IpAddr>().ok()),
        None => (
            spec.host.as_str(),
            std::fs::read_to_string("/etc/resolv.conf")
                .ok()
                .as_deref()
                .and_then(super::system_resolver),
        ),
    };
    let resolver = resolver.ok_or(Fail::unknown("query", "no_resolver"))?;
    if super::forbidden(&resolver) {
        return Err(Fail::unknown("query", "forbidden_destination"));
    }
    let server = SocketAddr::new(resolver, spec.port()?);
    let q = Question::of(name, spec, cx.family);
    let id = u16::from_be_bytes(
        crate::secrets::random_bytes::<2>().map_err(|_| Fail::unknown("query", "rng"))?,
    );
    let query = q.encode(id)?;
    let via = format!("resolver {resolver}");
    // The address family of the question is not that of the transport.
    let family = std::mem::replace(
        &mut cx.family,
        if resolver.is_ipv4() {
            Family::V4
        } else {
            Family::V6
        },
    );
    let out = ask(spec, cx, server, &query, &q, &via).await;
    cx.family = family;
    out
}

async fn ask(
    spec: &TargetSpec,
    cx: &mut Ctx,
    server: SocketAddr,
    query: &[u8],
    q: &Question,
    via: &str,
) -> Result<Done, Fail> {
    let t0 = Instant::now();
    if spec.options.tcp == Some(true) {
        let b = over_tcp(cx, server, query).await?;
        let r = dns::parse_response(&b).map_err(|_| malformed())?;
        return q.judge(spec, &r, ms(t0.elapsed()), via);
    }
    let sock = super::icmp::datagram(server, None)
        .map_err(|e| Fail::new("query", super::icmp::unreachable_reason(&e)).detail(via))?;
    let mut buf = [0u8; 4096];
    let mut late = Fail::new("query", "no_response").detail(via);
    let again = t0 + cx.left() / 3;
    let mut sent = 0;
    let r = loop {
        if sent == 0 || (sent == 1 && Instant::now() >= again) {
            sent += 1;
            if sent == 2 {
                cx.fact("repeated", 1.0);
            }
            if let Err(e) = sock.send(query).await {
                late = Fail::new("query", super::icmp::unreachable_reason(&e)).detail(via);
            }
        }
        let until = if sent == 1 { again } else { cx.deadline };
        match tokio::time::timeout_at(until.into(), sock.recv(&mut buf)).await {
            Err(_) if sent == 1 => {}
            Err(_) => return Err(late),
            Ok(Err(e)) => {
                late = Fail::new("query", super::icmp::unreachable_reason(&e)).detail(via);
                if sent == 2 {
                    return Err(late);
                }
                tokio::time::sleep_until(again.into()).await;
            }
            Ok(Ok(n)) => match dns::parse_response(&buf[..n]) {
                // Another id or question: not the answer, keep waiting.
                Ok(r) if buf[..2] != query[..2] || !r.answers(&q.name, q.qtype) => {
                    late = Fail::new("query", "wrong_answer").detail(via);
                }
                Ok(r) => break r,
                Err(_) => late = malformed().detail(via),
            },
        }
    };
    let took = ms(t0.elapsed());
    if !r.truncated {
        return q.judge(spec, &r, took, via);
    }
    cx.fact("tcp_fallback", 1.0);
    let b = over_tcp(cx, server, query).await.map_err(|f| {
        Fail::new("query", "tcp_fallback_failed")
            .after(took)
            .detail(format!(
                "{via}: the answer does not fit UDP and TCP failed ({})",
                f.reason
            ))
    })?;
    let r = dns::parse_response(&b).map_err(|_| malformed())?;
    q.judge(spec, &r, ms(t0.elapsed()), via)
}

pub(super) async fn dot(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let q = Question::encrypted(spec, cx.family);
    let (tcp, _) = cx.connect(&spec.host, spec.port()?).await?;
    let (mut s, _) = secure::tls_connect(cx, tcp, secure::server_name(spec), &["dot"]).await?;
    let id = u16::from_be_bytes(
        crate::secrets::random_bytes::<2>().map_err(|_| Fail::unknown("query", "rng"))?,
    );
    let query = q.encode(id)?;
    let t0 = Instant::now();
    let b = framed(cx, &mut s, &query).await?;
    let took = ms(t0.elapsed());
    cx.fact("query", took);
    let r = dns::parse_response(&b).map_err(|_| malformed())?;
    if r.id != id {
        return Err(Fail::new("query", "wrong_answer"));
    }
    q.judge(spec, &r, took, "DNS over TLS")
}

pub(super) async fn doh(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let q = Question::encrypted(spec, cx.family);
    let url = http::Url::of(spec, true, "/dns-query")?;
    // The id is 0 so that answers can be cached (RFC 8484, 4.1).
    let query = q.encode(0)?;
    let r = http::fetch(cx, &url, b"", Some(&query)).await?;
    let took = cx.facts.iter().find(|f| f.0 == "ttfb").map_or(0.0, |f| f.1);
    cx.fact("query", took);
    cx.fact("status", f64::from(r.status));
    if r.status != 200 {
        return Err(Fail::new("response", "unexpected_status")
            .after(took)
            .detail(format!("HTTP {}", r.status)));
    }
    let kind = r.headers.get("content-type").and_then(|v| v.to_str().ok());
    if !kind.is_some_and(|k| k.starts_with("application/dns-message")) {
        return Err(Fail::new("response", "not_a_dns_answer").after(took));
    }
    let a = dns::parse_response(&r.body).map_err(|_| malformed())?;
    q.judge(spec, &a, took, "DNS over HTTPS")
}

pub(super) async fn doq(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let q = Question::encrypted(spec, cx.family);
    let query = q.encode(0)?; // RFC 9250, 4.2.1
    let c = secure::quic_connect(
        cx,
        &spec.host,
        spec.port()?,
        secure::server_name(spec),
        &["doq"],
    )
    .await?;
    let t0 = Instant::now();
    let io = async {
        let (mut tx, mut rx) = c.conn.open_bi().await.map_err(|e| e.to_string())?;
        let mut m = (query.len() as u16).to_be_bytes().to_vec();
        m.extend_from_slice(&query);
        tx.write_all(&m).await.map_err(|e| e.to_string())?;
        tx.finish().map_err(|e| e.to_string())?;
        read_framed(&mut rx).await.map_err(|e| e.to_string())
    };
    let b = cx
        .within(Fail::new("query", "no_response"), io)
        .await?
        .map_err(|e| Fail::new("query", "doq_error").detail(e))?;
    let took = ms(t0.elapsed());
    cx.fact("query", took);
    let r = dns::parse_response(&b).map_err(|_| malformed())?;
    q.judge(spec, &r, took, "DNS over QUIC")
}

/// How a resolver is asked in a comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    Udp,
    /// DNS over TLS, verified for this name.
    Tls(&'static str),
}

/// One question to one resolver, for comparisons: the answer or the reason
/// there is none.
pub async fn lookup(
    name: &str,
    family: Family,
    server: IpAddr,
    via: Via,
    timeout: std::time::Duration,
) -> Result<(dns::Response, f64), &'static str> {
    let start = Instant::now();
    let mut cx = Ctx {
        family: if server.is_ipv4() {
            Family::V4
        } else {
            Family::V6
        },
        start,
        deadline: start + timeout,
        facts: Vec::new(),
        samples: None,
        roots: None,
    };
    let q = Question {
        name: name.into(),
        qtype: if family == Family::V4 {
            dns::TYPE_A
        } else {
            dns::TYPE_AAAA
        },
    };
    let id =
        u16::from_be_bytes(crate::secrets::random_bytes::<2>().map_err(|_| "no random numbers")?);
    let query = q.encode(id).map_err(|f| f.reason)?;
    let run = async {
        match via {
            Via::Tls(host) => {
                let (tcp, _) = cx.connect(&server.to_string(), 853).await?;
                let (mut s, _) = secure::tls_connect(&mut cx, tcp, host, &["dot"]).await?;
                framed(&cx, &mut s, &query).await
            }
            Via::Udp => {
                let sock = super::icmp::datagram(SocketAddr::new(server, 53), None)
                    .map_err(|e| Fail::new("query", super::icmp::unreachable_reason(&e)))?;
                let mut b = vec![0u8; 4096];
                for _ in 0..3 {
                    let _ = sock.send(&query).await;
                    if let Ok(Ok(n)) = tokio::time::timeout(timeout / 3, sock.recv(&mut b)).await
                        && b[..n].starts_with(&query[..2])
                    {
                        b.truncate(n);
                        return Ok(b);
                    }
                }
                Err(Fail::new("query", "no_response"))
            }
        }
    };
    let b = tokio::time::timeout(timeout, run)
        .await
        .map_err(|_| "no_response")?
        .map_err(|f| f.reason)?;
    let r = dns::parse_response(&b).map_err(|_| "malformed_response")?;
    if !r.answers(name, q.qtype) {
        return Err("wrong_answer");
    }
    Ok((r, ms(start.elapsed())))
}
