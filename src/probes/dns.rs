//! Minimal, bounded DNS codec for the DNS probes (one question).
//!
//! Replaces a general DNS library (Phase 8 dependency review): the probe
//! only needs to encode one question and read the header, the response code
//! and the answers. Compression pointers are followed backwards only, and the
//! codec caps every count, and checks every length against the
//! received buffer, so hostile responses cannot cause loops, amplification
//! or out-of-bounds reads.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

pub const TYPE_A: u16 = 1;
pub const TYPE_AAAA: u16 = 28;
const CLASS_IN: u16 = 1;
/// Answers beyond this many are not examined.
pub const MAX_ANSWERS: usize = 64;

/// One answer record. `text` is the readable value ("192.0.2.1", "10 mx.example").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub rtype: u16,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub id: u16,
    pub rcode: u8,
    /// The server cut the answer to fit a datagram: ask again over TCP.
    pub truncated: bool,
    /// Lower-case name and type of the (single) question it answers.
    pub question: Option<(String, u16)>,
    pub answer_count: u16,
    pub addresses: Vec<IpAddr>,
    pub records: Vec<Record>,
}

impl Response {
    /// Is this the answer to what was asked? A server may leave the question
    /// out only when it reports an error.
    pub fn answers(&self, name: &str, qtype: u16) -> bool {
        match &self.question {
            Some((n, t)) => *t == qtype && n.eq_ignore_ascii_case(name.trim_end_matches('.')),
            None => self.rcode != 0,
        }
    }
}

/// Record types a monitor can ask for.
pub const TYPES: &[(&str, u16)] = &[
    ("A", 1),
    ("AAAA", 28),
    ("CNAME", 5),
    ("MX", 15),
    ("TXT", 16),
    ("NS", 2),
    ("SOA", 6),
    ("SRV", 33),
    ("PTR", 12),
    ("CAA", 257),
];

pub fn type_code(name: &str) -> Option<u16> {
    TYPES
        .iter()
        .find(|t| t.0.eq_ignore_ascii_case(name))
        .map(|t| t.1)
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

/// Read a name, following compression pointers backwards only.
fn read_name(b: &[u8], mut i: usize) -> Result<String, &'static str> {
    let mut out = String::new();
    let mut limit = i;
    for _ in 0..128 {
        let len = *b.get(i).ok_or("truncated")?;
        match len {
            0 => return Ok(out),
            l if l & 0xc0 == 0xc0 => {
                let to = usize::from(u16_at(b, i)? & 0x3fff);
                // Strictly backwards: a pointer loop is impossible.
                if to >= limit {
                    return Err("bad_pointer");
                }
                (i, limit) = (to, to);
            }
            l if l & 0xc0 != 0 => return Err("bad_label"),
            l => {
                let end = i + 1 + usize::from(l);
                let label = b.get(i + 1..end).ok_or("truncated")?;
                if out.len() + label.len() > 253 {
                    return Err("name_too_long");
                }
                if !out.is_empty() {
                    out.push('.');
                }
                out.extend(label.iter().map(|c| match c {
                    33..=126 => char::from(*c),
                    _ => '?',
                }));
                i = end;
            }
        }
    }
    Err("name_too_long")
}

fn printable(b: &[u8]) -> String {
    b.iter()
        .take(255)
        .map(|c| match c {
            32..=126 => char::from(*c),
            _ => '?',
        })
        .collect()
}

/// Readable value of one record; `None` for types IVM does not show.
fn record_text(
    b: &[u8],
    rtype: u16,
    at: usize,
    rdata: &[u8],
) -> Result<Option<String>, &'static str> {
    Ok(Some(match rtype {
        2 | 5 | 12 => read_name(b, at)?,
        15 => format!("{} {}", u16_at(rdata, 0)?, read_name(b, at + 2)?),
        33 => format!(
            "{} {} {} {}",
            u16_at(rdata, 0)?,
            u16_at(rdata, 2)?,
            u16_at(rdata, 4)?,
            read_name(b, at + 6)?
        ),
        6 => read_name(b, at)?,
        16 => {
            let (mut i, mut out) = (0, String::new());
            while let Some(l) = rdata.get(i) {
                let part = rdata
                    .get(i + 1..i + 1 + usize::from(*l))
                    .ok_or("truncated")?;
                out.push_str(&printable(part));
                i += 1 + usize::from(*l);
            }
            out
        }
        257 => {
            let l = usize::from(*rdata.get(1).ok_or("truncated")?);
            let tag = rdata.get(2..2 + l).ok_or("truncated")?;
            format!(
                "{} {} {}",
                rdata[0],
                printable(tag),
                printable(rdata.get(2 + l..).unwrap_or(&[]))
            )
        }
        _ => return Ok(None),
    }))
}

pub fn parse_response(b: &[u8]) -> Result<Response, &'static str> {
    if b.len() < 12 {
        return Err("truncated");
    }
    let id = u16_at(b, 0)?;
    if b[2] & 0x80 == 0 {
        return Err("not_a_response");
    }
    let truncated = b[2] & 0x02 != 0;
    let rcode = b[3] & 0x0f;
    let qd = u16_at(b, 4)?;
    let an = u16_at(b, 6)?;
    if qd > 4 {
        return Err("too_many_questions");
    }
    let mut i = 12;
    let mut question = None;
    for n in 0..qd {
        let name = read_name(b, i)?;
        i = skip_name(b, i)?;
        if n == 0 {
            question = Some((name.to_ascii_lowercase(), u16_at(b, i)?));
        }
        i += 4;
    }
    let mut r = Response {
        id,
        rcode,
        truncated,
        question,
        answer_count: an,
        addresses: Vec::new(),
        records: Vec::new(),
    };
    for _ in 0..usize::from(an).min(MAX_ANSWERS) {
        // A cut answer may end anywhere: what was read so far is not used.
        match read_record(b, &mut i, &mut r) {
            Err(_) if truncated => break,
            x => x?,
        }
    }
    Ok(r)
}

fn read_record(b: &[u8], i: &mut usize, r: &mut Response) -> Result<(), &'static str> {
    *i = skip_name(b, *i)?;
    let rtype = u16_at(b, *i)?;
    let class = u16_at(b, *i + 2)?;
    let rdlen = usize::from(u16_at(b, *i + 8)?);
    let start = *i + 10;
    let rdata = b.get(start..start + rdlen).ok_or("truncated")?;
    *i = start + rdlen;
    if class != CLASS_IN {
        return Ok(());
    }
    let ip = match (rtype, rdlen) {
        (TYPE_A, 4) => Some(IpAddr::V4(Ipv4Addr::new(
            rdata[0], rdata[1], rdata[2], rdata[3],
        ))),
        (TYPE_AAAA, 16) => {
            let mut a = [0u8; 16];
            a.copy_from_slice(rdata);
            Some(IpAddr::V6(Ipv6Addr::from(a)))
        }
        _ => None,
    };
    let text = match ip {
        Some(ip) => {
            r.addresses.push(ip);
            Some(ip.to_string())
        }
        None => record_text(b, rtype, start, rdata)?,
    };
    if let Some(text) = text {
        r.records.push(Record { rtype, text });
    }
    Ok(())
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
