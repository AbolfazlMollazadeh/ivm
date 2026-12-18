//! Minimal, bounded DNS codec for the DNS probe (one A/AAAA question).
//!
//! Replaces a general DNS library (Phase 8 dependency review): the probe
//! only needs to encode one question and read the header, the response code
//! and address answers. Parsing never follows compression pointers (names
//! are only skipped), caps every count, and checks every length against the
//! received buffer, so hostile responses cannot cause loops, amplification
//! or out-of-bounds reads.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

pub const TYPE_A: u16 = 1;
pub const TYPE_AAAA: u16 = 28;
const CLASS_IN: u16 = 1;
/// Answers beyond this many are not examined.
pub const MAX_ANSWERS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub id: u16,
    pub rcode: u8,
    pub answer_count: u16,
    pub addresses: Vec<IpAddr>,
}

pub fn rcode_name(r: u8) -> &'static str {
    match r {
        0 => "NOERROR",
        1 => "FORMERR",
        2 => "SERVFAIL",
        3 => "NXDOMAIN",
        4 => "NOTIMP",
        5 => "REFUSED",
        _ => "OTHER",
    }
}

/// Encode a recursive query for `name` (absolute or relative, ASCII).
pub fn encode_query(id: u16, name: &str, qtype: u16) -> Result<Vec<u8>, &'static str> {
    let name = name.strip_suffix('.').unwrap_or(name);
    if name.is_empty() || name.len() > 253 {
        return Err("invalid_name");
    }
    let mut out = Vec::with_capacity(18 + name.len());
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&[0x01, 0x00]); // RD
    out.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 0]); // QD=1
    for label in name.split('.') {
        if label.is_empty()
            || label.len() > 63
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("invalid_name");
        }
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    out.extend_from_slice(&qtype.to_be_bytes());
    out.extend_from_slice(&CLASS_IN.to_be_bytes());
    Ok(out)
}

/// Skip a (possibly compressed) name; returns the offset after it.
fn skip_name(b: &[u8], mut i: usize) -> Result<usize, &'static str> {
    for _ in 0..128 {
        let len = *b.get(i).ok_or("truncated")?;
        match len {
            0 => return Ok(i + 1),
            l if l & 0xc0 == 0xc0 => {
                b.get(i + 1).ok_or("truncated")?;
                return Ok(i + 2); // pointer ends the name; never followed
            }
            l if l & 0xc0 != 0 => return Err("bad_label"),
            l => i += 1 + l as usize,
        }
    }
    Err("name_too_long")
}

fn u16_at(b: &[u8], i: usize) -> Result<u16, &'static str> {
    Ok(u16::from_be_bytes([
        *b.get(i).ok_or("truncated")?,
        *b.get(i + 1).ok_or("truncated")?,
    ]))
}

pub fn parse_response(b: &[u8]) -> Result<Response, &'static str> {
    if b.len() < 12 {
        return Err("truncated");
    }
    let id = u16_at(b, 0)?;
    if b[2] & 0x80 == 0 {
        return Err("not_a_response");
    }
    let rcode = b[3] & 0x0f;
    let qd = u16_at(b, 4)?;
    let an = u16_at(b, 6)?;
    if qd > 4 {
        return Err("too_many_questions");
    }
    let mut i = 12;
    for _ in 0..qd {
        i = skip_name(b, i)? + 4;
    }
    let mut addresses = Vec::new();
    for _ in 0..usize::from(an).min(MAX_ANSWERS) {
        i = skip_name(b, i)?;
        let rtype = u16_at(b, i)?;
        let class = u16_at(b, i + 2)?;
        let rdlen = usize::from(u16_at(b, i + 8)?);
        let start = i + 10;
        let rdata = b.get(start..start + rdlen).ok_or("truncated")?;
        match (rtype, class, rdlen) {
            (TYPE_A, CLASS_IN, 4) => addresses.push(IpAddr::V4(Ipv4Addr::new(
                rdata[0], rdata[1], rdata[2], rdata[3],
            ))),
            (TYPE_AAAA, CLASS_IN, 16) => {
                let mut a = [0u8; 16];
                a.copy_from_slice(rdata);
                addresses.push(IpAddr::V6(Ipv6Addr::from(a)));
            }
            _ => {}
        }
        i = start + rdlen;
    }
    Ok(Response {
        id,
        rcode,
        answer_count: an,
        addresses,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_and_parse() {
        let q = encode_query(0x1234, "probe.example.", TYPE_A).unwrap();
        assert_eq!(&q[..4], &[0x12, 0x34, 0x01, 0x00]);
        assert!(q.ends_with(&[7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 0, 0, 1, 0, 1]));
        for bad in [
            "",
            "a..b",
            &"x".repeat(64),
            "bad name",
            &format!("{}.a", "a.".repeat(130)),
        ] {
            assert!(encode_query(1, bad, TYPE_A).is_err(), "{bad}");
        }
        // Response: question + A answer with a compression pointer + AAAA.
        let mut r = q.clone();
        r[2] = 0x81;
        r[3] = 0x80;
        r[7] = 2;
        r.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 192, 0, 2, 7]);
        r.extend_from_slice(&[0xc0, 12, 0, 28, 0, 1, 0, 0, 0, 60, 0, 16]);
        r.extend_from_slice(&[0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        let p = parse_response(&r).unwrap();
        assert_eq!((p.id, p.rcode, p.answer_count), (0x1234, 0, 2));
        assert_eq!(
            p.addresses,
            [
                "192.0.2.7".parse::<IpAddr>().unwrap(),
                "2001:db8::1".parse().unwrap()
            ]
        );
    }

    #[test]
    fn hostile_responses_are_bounded() {
        let mut base = encode_query(7, "a.example", TYPE_A).unwrap();
        base[2] = 0x81;
        // Claims 65535 answers but carries none: no allocation, just an error.
        let mut r = base.clone();
        r[6] = 0xff;
        r[7] = 0xff;
        assert_eq!(parse_response(&r), Err("truncated"));
        // rdlength beyond the buffer.
        let mut r = base.clone();
        r[7] = 1;
        r.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 1, 0xff, 0xff, 1, 2]);
        assert_eq!(parse_response(&r), Err("truncated"));
        // Self-referencing pointer: skipped, never followed.
        let mut r = base.clone();
        r[7] = 1;
        r.extend_from_slice(&[0xc0, 0x1e, 0, 1, 0, 1, 0, 0, 0, 1, 0, 4, 1, 2, 3, 4]);
        assert!(parse_response(&r).is_ok());
        // Reserved label bits, a query instead of a response, garbage.
        let mut r = base.clone();
        r[12] = 0x80;
        assert_eq!(parse_response(&r), Err("bad_label"));
        assert_eq!(
            parse_response(&encode_query(1, "x", TYPE_A).unwrap()),
            Err("not_a_response")
        );
        assert_eq!(parse_response(&[1, 2, 3]), Err("truncated"));
        for n in 0..base.len() {
            let _ = parse_response(&base[..n]);
        }
    }
}
