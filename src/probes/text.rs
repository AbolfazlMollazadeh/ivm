//! TCP connections, optional reply validation, and SSH identification.

use super::{Ctx, Done, Fail, TargetSpec, done, ms};
use std::time::Instant;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

/// `\r`, `\n`, `\t`, `\\` and `\xNN` in operator text.
pub(super) fn unescape(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut it = s.bytes().peekable();
    while let Some(b) = it.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match it.next() {
            Some(b'r') => out.push(b'\r'),
            Some(b'n') => out.push(b'\n'),
            Some(b't') => out.push(b'\t'),
            Some(b'x') => {
                let hex: String = [it.next(), it.next()]
                    .into_iter()
                    .flatten()
                    .map(char::from)
                    .collect();
                out.push(u8::from_str_radix(&hex, 16).unwrap_or(b'?'));
            }
            Some(c) => out.push(c),
            None => out.push(b'\\'),
        }
    }
    out
}

pub(super) fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

/// Read until `enough` accepts the bytes, the peer closes, or `max`.
async fn read_until<R: AsyncRead + Unpin>(
    r: &mut R,
    buf: &mut Vec<u8>,
    max: usize,
    enough: impl Fn(&[u8]) -> bool,
) -> std::io::Result<bool> {
    let mut chunk = [0u8; 1024];
    while !enough(buf) {
        let room = max.saturating_sub(buf.len()).min(chunk.len());
        if room == 0 {
            return Ok(false);
        }
        match r.read(&mut chunk[..room]).await? {
            0 => return Ok(false),
            n => buf.extend_from_slice(&chunk[..n]),
        }
    }
    Ok(true)
}

pub(super) async fn tcp(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let t0 = Instant::now();
    let (mut s, addr) = cx.connect(&spec.host, spec.port()?).await?;
    let connect = cx
        .facts
        .iter()
        .find(|f| f.0 == "connect")
        .map_or(0.0, |f| f.1);
    let want = unescape(spec.expect.as_deref().unwrap_or_default());
    if want.is_empty() && spec.options.send.is_none() {
        return done("connect", connect, addr.to_string());
    }
    if let Some(m) = &spec.options.send {
        cx.within(Fail::new("request", "timeout"), s.write_all(&unescape(m)))
            .await?
            .map_err(|_| Fail::new("request", "write_failed"))?;
    }
    let mut buf = Vec::new();
    let enough = |b: &[u8]| {
        if want.is_empty() {
            !b.is_empty()
        } else {
            contains(b, &want)
        }
    };
    let read = cx
        .within(
            Fail::new("response", "no_reply"),
            read_until(&mut s, &mut buf, 16 * 1024, enough),
        )
        .await;
    match read {
        Ok(Ok(true)) => {
            cx.fact("reply", ms(t0.elapsed()));
            done(
                "response",
                connect,
                format!("{addr}, expected reply received"),
            )
        }
        Err(f) if buf.is_empty() => Err(f),
        Ok(Err(e)) if buf.is_empty() => Err(Fail::new("response", super::classify_connect(&e))),
        _ if buf.is_empty() => Err(Fail::new("response", "closed_early")),
        _ => Err(Fail::new("response", "unexpected_reply")),
    }
}

/// The identification line ("SSH-2.0-…"), after optional server text.
fn ssh_id(b: &[u8]) -> Option<&[u8]> {
    let mut lines = b.split_inclusive(|c| *c == b'\n');
    lines
        .find(|l| l.starts_with(b"SSH-") && l.ends_with(b"\n"))
        .map(|l| l.strip_suffix(b"\n").unwrap_or(l))
        .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
}

/// Identification only; optionally the server's key exchange offer. IVM never
/// authenticates and never runs anything.
pub(super) async fn ssh(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let (mut s, _) = cx.connect(&spec.host, spec.port()?).await?;
    let t0 = Instant::now();
    let mut buf = Vec::new();
    let got = cx
        .within(
            Fail::new("response", "no_banner"),
            read_until(&mut s, &mut buf, 8192, |b| {
                ssh_id(b).is_some()
                    // Not SSH: stop at the first complete foreign answer.
                    || (b.starts_with(b"HTTP/") && b.contains(&b'\n'))
            }),
        )
        .await?;
    if let Err(e) = &got
        && buf.is_empty()
    {
        return Err(Fail::new("response", super::classify_connect(e)));
    }
    let Some(id) = ssh_id(&buf).map(|l| String::from_utf8_lossy(l).into_owned()) else {
        return Err(Fail::new(
            "response",
            if buf.is_empty() {
                "closed_early"
            } else {
                "not_ssh"
            },
        ));
    };
    let banner = ms(t0.elapsed());
    cx.fact("banner", banner);
    let id: String = id.chars().take(100).collect();
    if !id.starts_with("SSH-2.0-") && !id.starts_with("SSH-1.99-") {
        return Err(Fail::new("response", "ssh_version").detail(id));
    }
    let _ = s
        .write_all(format!("SSH-2.0-IVM_{}\r\n", env!("CARGO_PKG_VERSION")).as_bytes())
        .await;
    if spec.options.handshake == Some(true) {
        // Binary packet: length, padding length, then SSH_MSG_KEXINIT (20).
        let end = buf.windows(4).position(|w| w == b"SSH-").unwrap_or(0);
        let nl = buf[end..].iter().position(|b| *b == b'\n').unwrap_or(0) + end + 1;
        let mut packet = buf.split_off(nl.min(buf.len()));
        let ok = cx
            .within(
                Fail::new("handshake", "no_key_exchange").detail(id.clone()),
                read_until(&mut s, &mut packet, 40_000, |b| b.len() >= 6),
            )
            .await?;
        if !matches!(ok, Ok(true)) || packet[5] != 20 {
            return Err(Fail::new("handshake", "no_key_exchange").detail(id));
        }
        cx.fact("handshake", ms(t0.elapsed()));
    }
    let _ = s.shutdown().await;
    done("response", ms(cx.start.elapsed()), id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_identification() {
        assert_eq!(unescape(r"PING\r\n\x00\\"), b"PING\r\n\0\\");
        assert!(contains(b"+PONG\r\n", b"PONG") && !contains(b"x", b""));
        assert_eq!(
            ssh_id(b"welcome\r\nSSH-2.0-OpenSSH_9.6 x\r\n\0\0"),
            Some(&b"SSH-2.0-OpenSSH_9.6 x"[..])
        );
        assert_eq!(ssh_id(b"SSH-2.0-incomplete"), None);
    }
}
