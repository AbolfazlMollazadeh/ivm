//! Default monitors for a new server node.
//!
//! One profile applies to all nodes. A ledger remembers what was created for
//! which node, so applying it again changes nothing: a monitor the operator
//! deleted stays deleted, one they edited keeps their values, and only
//! untouched ones follow a changed profile. Nodes from before this release
//! get nothing until the operator asks for it.

use crate::domain::UnixMillis;
use crate::probes::{Options, Protocol};
use crate::targets::{self, Families, Group, NewTarget, Target, TargetError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

pub const SETTING: &str = "provision_profile";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// Stable name of the item in the ledger.
    pub key: String,
    pub enabled: bool,
    pub name: String,
    pub protocol: Protocol,
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub expect: Option<String>,
    pub families: Families,
    pub interval_s: u32,
    #[serde(default)]
    pub options: Options,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// Give new nodes these monitors when they pair.
    pub enabled: bool,
    pub items: Vec<Item>,
}

fn item(key: &str, name: &str, protocol: Protocol, host: &str, families: Families) -> Item {
    Item {
        key: key.into(),
        enabled: true,
        name: name.into(),
        protocol,
        host: host.into(),
        port: protocol.default_port(),
        path: None,
        expect: None,
        families,
        interval_s: 60,
        options: Options::default(),
    }
}

impl Default for Profile {
    /// Small checks against several independent providers, so that one
    /// provider's trouble does not look like the node's.
    fn default() -> Self {
        use Families::{Both, V4, V6};
        use Protocol::*;
        let slow = |mut i: Item| {
            i.interval_s = 300;
            i
        };
        let web = |mut i: Item, path: &str| {
            i.path = Some(path.into());
            i.expect = Some("204".into());
            i
        };
        Self {
            enabled: true,
            items: vec![
                item("ping-cloudflare", "Ping Cloudflare", Icmp, "1.1.1.1", V4),
                item("ping-google", "Ping Google", Icmp, "8.8.8.8", V4),
                item("ping-quad9", "Ping Quad9", Icmp, "9.9.9.9", V4),
                item(
                    "ping6-cloudflare",
                    "Ping Cloudflare IPv6",
                    Icmp,
                    "2606:4700:4700::1111",
                    V6,
                ),
                item(
                    "ping6-google",
                    "Ping Google IPv6",
                    Icmp,
                    "2001:4860:4860::8888",
                    V6,
                ),
                item(
                    "dns-cloudflare",
                    "DNS Cloudflare",
                    Dns,
                    "example.com@1.1.1.1",
                    V4,
                ),
                item("dns-quad9", "DNS Quad9", Dns, "example.com@9.9.9.9", V4),
                web(
                    item(
                        "https-google",
                        "HTTPS Google",
                        Https,
                        "www.google.com",
                        Both,
                    ),
                    "/generate_204",
                ),
                web(
                    item(
                        "https-cloudflare",
                        "HTTPS Cloudflare",
                        Https,
                        "cp.cloudflare.com",
                        Both,
                    ),
                    "/generate_204",
                ),
                slow(item(
                    "http3-cloudflare",
                    "HTTP/3 Cloudflare",
                    Http3,
                    "cloudflare-quic.com",
                    V4,
                )),
                slow(item(
                    "ntp-cloudflare",
                    "Clock against Cloudflare",
                    Ntp,
                    "time.cloudflare.com",
                    V4,
                )),
            ],
        }
    }
}

impl Item {
    fn target(&self, source: i64) -> NewTarget {
        NewTarget {
            name: self.name.clone(),
            group: Group::International,
            protocol: self.protocol,
            host: self.host.clone(),
            port: self.port,
            path: self.path.clone(),
            expect: self.expect.clone(),
            families: self.families,
            interval_s: self.interval_s,
            timeout_ms: 5000,
            // The profile is the operator's approval, for all its nodes.
            approved: true,
            agent_id: (source != MOTHER).then_some(source),
            options: self.options.clone(),
        }
    }
}

impl Profile {
    pub fn validate(&self) -> Result<(), String> {
        if self.items.len() > 40 {
            return Err("a profile has at most 40 monitors".into());
        }
        let mut seen = std::collections::HashSet::new();
        for i in &self.items {
            let ok = (1..=40).contains(&i.key.len())
                && i.key
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
            if !ok || !seen.insert(&i.key) {
                return Err(format!("{}: the item key is invalid or used twice", i.name));
            }
            i.target(MOTHER)
                .validate()
                .map_err(|e| format!("{}: {e}", i.name))?;
        }
        Ok(())
    }
}

pub fn profile(c: &Connection) -> rusqlite::Result<Profile> {
    Ok(crate::settings::get(c, SETTING)?.unwrap_or_default())
}

/// Source of the ledger for this server; nodes use their id.
pub const MOTHER: i64 = 0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Done {
    pub created: usize,
    pub updated: usize,
    /// Deleted by the operator, so not created again.
    pub left_deleted: usize,
    /// Edited by the operator, so not changed.
    pub left_edited: usize,
    /// The same check already existed.
    pub already: usize,
}

/// What a monitor measures and how often, for "was it edited?".
fn same(t: &Target, n: &NewTarget) -> bool {
    t.enabled && t.diff(n).0.is_empty()
}

/// Bring one source to the profile. `restore`: also bring back deleted and
/// edited ones. Monitors that did not come from the profile stay as they are.
pub fn apply(
    c: &mut Connection,
    source: i64,
    p: &Profile,
    restore: bool,
    now: UnixMillis,
) -> Result<Done, TargetError> {
    let mut out = Done::default();
    for i in p.items.iter().filter(|i| i.enabled) {
        let want = i.target(source);
        let old: Option<(Option<i64>, String)> = c
            .query_row(
                "SELECT target_id, spec FROM provisioned WHERE source = ?1 AND item = ?2",
                params![source, i.key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let current = match &old {
            Some((Some(id), _)) => targets::list(c)?.into_iter().find(|t| t.id == *id),
            _ => None,
        };
        let id = match (&old, current) {
            (Some(_), None) if !restore => {
                out.left_deleted += 1;
                continue;
            }
            (Some((_, spec)), Some(t)) => {
                let untouched = serde_json::from_str::<NewTarget>(spec).is_ok_and(|s| same(&t, &s));
                if same(&t, &want) {
                    continue;
                }
                if !untouched && !restore {
                    out.left_edited += 1;
                    continue;
                }
                match targets::update(c, t.id, &want, true, now) {
                    Ok(_) => out.updated += 1,
                    Err(TargetError::Duplicate(_)) => {
                        out.already += 1;
                        continue;
                    }
                    Err(e) => return Err(e),
                }
                if !t.enabled {
                    targets::set_enabled(c, t.id, true, now)?;
                }
                t.id
            }
            (_, None) => match targets::add(c, &want, now) {
                Ok(id) => {
                    out.created += 1;
                    id
                }
                // The operator has this check already: it stays theirs.
                Err(TargetError::Duplicate(_)) => {
                    out.already += 1;
                    continue;
                }
                Err(e) => return Err(e),
            },
            (None, Some(_)) => continue,
        };
        c.execute(
            "INSERT OR REPLACE INTO provisioned(source, item, target_id, created_ms, spec) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![source, i.key, id, now.0, serde_json::to_string(&want).unwrap_or_default()],
        )?;
    }
    Ok(out)
}

/// Bring every source that already has default monitors to a new profile.
pub fn apply_all(c: &mut Connection, p: &Profile, now: UnixMillis) -> Result<Done, TargetError> {
    let sources: Vec<i64> = c
        .prepare("SELECT DISTINCT source FROM provisioned")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut all = Done::default();
    for s in sources {
        let d = apply(c, s, p, false, now)?;
        all.created += d.created;
        all.updated += d.updated;
        all.left_deleted += d.left_deleted;
        all.left_edited += d.left_edited;
        all.already += d.already;
    }
    Ok(all)
}

/// A removed node's ledger ends with it; ids can be used again.
pub fn forget(c: &Connection, source: i64) -> rusqlite::Result<()> {
    c.execute("DELETE FROM provisioned WHERE source = ?1", [source])?;
    Ok(())
}

/// Sources that have (or had) default monitors.
pub fn sources(c: &Connection) -> rusqlite::Result<Vec<i64>> {
    c.prepare("SELECT DISTINCT source FROM provisioned")?
        .query_map([], |r| r.get(0))?
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Db, OpenMode};

    #[test]
    fn profile_applies_once_and_respects_the_operator() {
        let d = tempfile::tempdir().unwrap();
        let mut db = Db::open(&d.path().join("p.db"), OpenMode::ReadWriteMigrate).unwrap();
        let c = db.connection_mut();
        c.execute_batch("INSERT INTO agents(id, name, token_hash, created_ms) VALUES (7,'a',x'01',1),(8,'b',x'02',1);").unwrap();
        let mut p = Profile::default();
        p.validate().unwrap();
        let n = p.items.len();
        let now = |i: i64| UnixMillis(1_000_000 + i);
        assert_eq!(apply(c, 7, &p, false, now(0)).unwrap().created, n);
        assert_eq!(
            apply(c, 7, &p, false, now(1)).unwrap(),
            Done::default(),
            "again: nothing"
        );
        let find = |c: &Connection, name: &str| {
            targets::list(c)
                .unwrap()
                .into_iter()
                .find(|t| t.name == name && t.agent_id == Some(7))
        };

        // One deleted, one edited, one paused; then the profile changes.
        targets::remove(c, find(c, "Ping Google").unwrap().id).unwrap();
        let t = find(c, "Ping Quad9").unwrap();
        let mut e = p
            .items
            .iter()
            .find(|i| i.key == "ping-quad9")
            .unwrap()
            .target(7);
        e.interval_s = 30;
        targets::update(c, t.id, &e, true, now(2)).unwrap();
        targets::set_enabled(c, find(c, "DNS Quad9").unwrap().id, false, now(2)).unwrap();
        for i in &mut p.items {
            i.interval_s = 120;
        }
        let r = apply_all(c, &p, now(3)).unwrap();
        assert_eq!(
            (r.created, r.left_deleted, r.left_edited, r.updated),
            (0, 1, 2, n - 3)
        );
        assert_eq!(find(c, "Ping Quad9").unwrap().interval_s, 30);
        assert_eq!(find(c, "Ping Cloudflare").unwrap().interval_s, 120);
        assert!(!find(c, "DNS Quad9").unwrap().enabled);
        assert!(
            targets::list(c)
                .unwrap()
                .iter()
                .all(|t| t.agent_id == Some(7)),
            "node 8 was never asked for"
        );

        // The operator's own monitors survive a restore.
        let mut own = p.items[0].target(7);
        own.name = "Mine".into();
        own.host = "192.0.2.77".into();
        targets::add(c, &own, now(4)).unwrap();
        let r = apply(c, 7, &p, true, now(5)).unwrap();
        assert_eq!((r.created, r.updated), (1, 2));
        assert!(find(c, "Mine").is_some() && find(c, "DNS Quad9").unwrap().enabled);
        assert_eq!(targets::list(c).unwrap().len(), n + 1);
        // An existing equal check is not doubled.
        let mut same = p.items[0].target(8);
        same.name = "Already here".into();
        targets::add(c, &same, now(6)).unwrap();
        let r = apply(c, 8, &p, false, now(7)).unwrap();
        assert_eq!((r.created, r.already), (n - 1, 1));
    }
}
