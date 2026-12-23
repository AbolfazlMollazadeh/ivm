//! The monitors every server starts with.
//!
//! Added once per server. Whoever deletes or changes one afterwards keeps
//! that decision: nothing here runs a second time for the same server.

use super::{Families, Group, NewTarget, TargetError, add, list};
use crate::domain::UnixMillis;
use crate::probes::Protocol;
use rusqlite::Connection;

/// Websites, checked with a full HTTPS request and certificate check.
const SITES: [(&str, &str); 3] = [
    ("Google", "google.com"),
    ("Cloudflare", "cloudflare.com"),
    ("GitHub", "github.com"),
];

/// Public resolvers, checked with a real question whose answer must fit.
const RESOLVERS: [(&str, &str); 6] = [
    ("Google DNS Primary", "8.8.8.8"),
    ("Google DNS Secondary", "8.8.4.4"),
    ("Cloudflare DNS Primary", "1.1.1.1"),
    ("Cloudflare DNS Secondary", "1.0.0.1"),
    ("Quad9 DNS", "9.9.9.9"),
    ("OpenDNS", "208.67.222.222"),
];

/// The name asked for: reserved for examples, always resolvable.
const QUESTION: &str = "example.com";

/// Sources that got their monitors already.
const SETTING: &str = "default_monitors";

fn all(agent: Option<i64>) -> Vec<NewTarget> {
    let new = |name: &str, protocol, host: String, path: Option<String>| NewTarget {
        name: name.into(),
        group: Group::International,
        protocol,
        host,
        port: None,
        path,
        expect: None,
        families: Families::V4,
        interval_s: 60,
        timeout_ms: 5000,
        approved: true,
        agent_id: agent,
    };
    let sites = SITES
        .iter()
        .map(|(n, h)| new(n, Protocol::Https, (*h).into(), Some("/".into())));
    let dns = RESOLVERS
        .iter()
        .map(|(n, ip)| new(n, Protocol::Dns, format!("{QUESTION}@{ip}"), None));
    sites.chain(dns).collect()
}

/// The server a monitor measures: a resolver by its address.
fn destination(host: &str) -> &str {
    host.rsplit_once('@')
        .map_or(host, |h| h.1)
        .trim_end_matches('.')
}

/// Add the standard monitors to a source that never had them. One that is
/// already monitored there, in whatever way, is left alone. Returns how many
/// were added.
pub fn seed(c: &mut Connection, agent: Option<i64>, now: UnixMillis) -> Result<usize, TargetError> {
    let key = agent.map_or("mother".into(), |a| format!("agent-{a}"));
    let mut done: Vec<String> = crate::settings::get(c, SETTING)?.unwrap_or_default();
    if done.contains(&key) {
        return Ok(0);
    }
    // Recorded first: an interrupted run must not bring anything back.
    done.push(key);
    crate::settings::put(c, SETTING, &done)?;
    let have: Vec<String> = list(c)?
        .into_iter()
        .filter(|t| t.agent_id == agent)
        .map(|t| destination(&t.host).to_ascii_lowercase())
        .collect();
    let mut n = 0;
    for t in all(agent) {
        if !have.iter().any(|h| h == destination(&t.host)) {
            add(c, &t, now)?;
            n += 1;
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Db, OpenMode};

    #[test]
    fn added_once_without_duplicates_and_never_again() {
        let d = tempfile::tempdir().unwrap();
        let mut db = Db::open(&d.path().join("a.db"), OpenMode::ReadWriteMigrate).unwrap();
        db.connection()
            .execute_batch(
                "INSERT INTO agents(id, name, token_hash, created_ms) VALUES (7, 'Edge', x'01', 1)",
            )
            .unwrap();
        let c = db.connection_mut();
        let now = UnixMillis(1_700_000_000_000);
        // The operator already pings one resolver and checks one site.
        let mut mine = all(None).remove(0);
        mine.protocol = Protocol::Icmp;
        mine.host = "8.8.8.8".into();
        mine.path = None;
        add(c, &mine, now).unwrap();
        assert_eq!(seed(c, None, now).unwrap(), 8);
        let hosts: Vec<String> = list(c).unwrap().into_iter().map(|t| t.host).collect();
        assert_eq!(hosts.len(), 9);
        assert!(!hosts.contains(&"example.com@8.8.8.8".to_string()));
        // Deleted or paused ones stay that way.
        let id = list(c).unwrap()[3].id;
        super::super::remove(c, id).unwrap();
        assert_eq!(seed(c, None, now).unwrap(), 0);
        assert_eq!(list(c).unwrap().len(), 8);
        // Each node has its own.
        assert_eq!(seed(c, Some(7), now).unwrap(), 9);
        assert_eq!(seed(c, Some(7), now).unwrap(), 0);
        assert!(all(None).iter().all(|t| t.validate().is_ok()));
    }
}
