//! Route change detection: a short list of routes the operator wants to
//! follow, each measured every half hour and compared with what was seen
//! before.
//!
//! Routers that stay silent say nothing, and a path shared between several
//! routers shows another one of them each time. So a change needs routers
//! that were never seen on the old path, and a second measurement that finds
//! them again. A change of route is normal operation of the Internet: it is
//! shown, never alerted, and never called an outage.

use super::report::Report;
use super::{Name, Tool};
use crate::domain::UnixMillis;
use crate::probes::Family;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Routers by hop; an empty hop did not answer.
type Hops = Vec<Vec<String>>;

/// Time between two measurements of one route.
pub const EVERY_MS: i64 = 30 * 60_000;
/// A different path is measured again after this time before it counts.
const AGAIN_MS: i64 = 2 * 60_000;
/// Routes followed at most, on this server and all nodes together.
pub const MAX_WATCHES: i64 = 10;
/// Paths kept per route.
const KEEP: i64 = 20;
/// A path seen this recently is an alternate, not a new one.
const ALTERNATE_MS: i64 = 24 * 3_600_000;
/// Routers kept per hop of a shared path.
const PER_HOP: usize = 8;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewWatch {
    pub target: String,
    #[serde(default)]
    pub family: Option<Family>,
    #[serde(default)]
    pub source: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Watch {
    pub id: i64,
    /// The node that measures; `None`: this server.
    pub source: Option<i64>,
    pub source_name: Option<String>,
    pub target: String,
    pub family: Option<Family>,
    pub created_ms: i64,
    pub last_ms: Option<i64>,
    pub last_error: Option<String>,
    /// The newest measurement took another path; not confirmed yet.
    pub unconfirmed: bool,
    /// Newest first.
    pub routes: Vec<Route>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Route {
    pub dest: String,
    pub first_ms: i64,
    pub last_ms: i64,
    pub seen: i64,
    pub reached: bool,
    /// first, changed, alternate, address
    pub kind: String,
    pub change: Option<String>,
    pub hops: Hops,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Pending {
    hops: Hops,
    reached: bool,
}

pub fn add(c: &Connection, w: &NewWatch, now: UnixMillis) -> Result<i64, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let t = tool(&w.target, w.family);
    t.validate()?;
    let n: i64 = c
        .query_row("SELECT COUNT(*) FROM route_watches", [], |r| r.get(0))
        .map_err(e)?;
    let same: Option<i64> = c
        .query_row(
            "SELECT id FROM route_watches WHERE lower(target) = lower(?1) AND family IS ?2 AND agent_id IS ?3",
            params![w.target, w.family.map(Family::as_str), w.source],
            |r| r.get(0),
        )
        .optional()
        .map_err(e)?;
    if same.is_some() {
        return Err("this route is on the list already".into());
    }
    if n >= MAX_WATCHES {
        return Err(format!(
            "at most {MAX_WATCHES} routes are followed; remove one first"
        ));
    }
    c.execute(
        "INSERT INTO route_watches(agent_id, target, family, created_ms, due_ms) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![w.source, w.target, w.family.map(Family::as_str), now.0],
    )
    .map_err(e)?;
    Ok(c.last_insert_rowid())
}

pub fn remove(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM route_watches WHERE id = ?1", [id])? > 0)
}

/// Measure this route at the next opportunity.
pub fn soon(c: &Connection, id: i64, now: UnixMillis) -> rusqlite::Result<bool> {
    Ok(c.execute(
        "UPDATE route_watches SET due_ms = ?2 WHERE id = ?1",
        params![id, now.0],
    )? > 0)
}

fn tool(target: &str, family: Option<Family>) -> Tool {
    Tool {
        tool: Name::Route,
        target: target.into(),
        family,
    }
}

fn family(s: Option<String>) -> Option<Family> {
    s.map(|f| if f == "v6" { Family::V6 } else { Family::V4 })
}

/// The route that is due now, if any, queued: its run, source and request.
/// One at a time, so that measurements never pile up.
pub fn due(c: &Connection, now: UnixMillis) -> rusqlite::Result<Option<(i64, Option<i64>, Tool)>> {
    type Row = (i64, Option<i64>, String, Option<String>, Option<i64>);
    let row: Option<Row> = c
        .query_row(
            "SELECT w.id, w.agent_id, w.target, w.family, a.last_seen_ms FROM route_watches w LEFT JOIN agents a ON a.id = w.agent_id
             WHERE w.due_ms <= ?1 ORDER BY w.due_ms LIMIT 1",
            [now.0],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((id, agent, target, fam, seen)) = row else {
        return Ok(None);
    };
    let later = |ms: i64, why: Option<&str>| {
        c.execute(
            "UPDATE route_watches SET due_ms = ?2, last_error = COALESCE(?3, last_error) WHERE id = ?1",
            params![id, now.0 + ms, why],
        )
    };
    if agent.is_some() && crate::agents::state(seen, now) != "online" {
        later(5 * 60_000, Some("the node does not report at the moment"))?;
        return Ok(None);
    }
    later(EVERY_MS, None)?;
    let t = tool(&target, family(fam));
    Ok(super::create(c, agent, &t, Some(id), now)
        .ok()
        .map(|run| (run, agent, t)))
}

// -------------------------------------------------------------- comparison

fn routers(h: &Hops) -> BTreeSet<&String> {
    h.iter().flatten().collect()
}

/// What makes `new` another path than `old`, in plain words; `None` when it
/// can be the same one.
fn difference(old: &Hops, old_reached: bool, new: &Hops, new_reached: bool) -> Option<String> {
    let known = routers(old);
    // Hops where the old path was seen too: a router that was silent then is
    // no news.
    let both: Vec<usize> = (0..new.len().min(old.len()))
        .filter(|i| !new[*i].is_empty() && !old[*i].is_empty())
        .collect();
    let moved: Vec<usize> = both
        .iter()
        .copied()
        .filter(|i| new[*i].iter().all(|a| !known.contains(a)))
        .collect();
    let longer = (old_reached && new_reached).then(|| new.len() as i64 - old.len() as i64);
    let longer = longer.filter(|d| d.abs() >= 2);
    let many = moved.len() >= 2 || (moved.len() == 1 && both.len() <= 3 && new.len() <= 4);
    if !many && longer.is_none() {
        return None;
    }
    let mut v = Vec::new();
    if let Some(first) = moved.first().filter(|_| many) {
        v.push(format!(
            "{} of {} comparable hops use other routers, the first at hop {}",
            moved.len(),
            both.len(),
            first + 1
        ));
    }
    if let Some(d) = longer {
        v.push(format!(
            "the path is {} hops {}",
            d.abs(),
            if d > 0 { "longer" } else { "shorter" }
        ));
    }
    Some(v.join("; "))
}

/// Add routers of the same path that were not seen before.
fn merge(old: &mut Hops, new: &Hops) {
    for (i, h) in new.iter().enumerate() {
        match old.get_mut(i) {
            Some(o) => {
                for a in h {
                    if !o.contains(a) && o.len() < PER_HOP {
                        o.push(a.clone());
                    }
                }
            }
            None => old.push(h.clone()),
        }
    }
}

fn json(v: &impl Serialize) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn hops_of(s: &str) -> Hops {
    serde_json::from_str(s).unwrap_or_default()
}

/// Judge one measurement of a followed route.
pub(super) fn observe(
    c: &Connection,
    watch: i64,
    r: Result<Report, String>,
    now: i64,
) -> rusqlite::Result<()> {
    let pending: Option<Option<String>> = c
        .query_row(
            "SELECT pending FROM route_watches WHERE id = ?1",
            [watch],
            |r| r.get(0),
        )
        .optional()?;
    // Removed meanwhile.
    let Some(pending) = pending else {
        return Ok(());
    };
    let fail = |why: &str| {
        c.execute(
            "UPDATE route_watches SET last_ms = ?2, last_error = ?3, pending = NULL WHERE id = ?1",
            params![watch, now, why],
        )
        .map(|_| ())
    };
    let r = match r {
        Ok(r) if r.path.iter().any(|h| !h.is_empty()) => r,
        Ok(r) => return fail(&r.summary),
        Err(e) => return fail(&e),
    };
    let dest = r
        .measured
        .iter()
        .find(|m| m.0 == "Destination")
        .map_or(String::new(), |m| m.1.clone());
    c.execute(
        "UPDATE route_watches SET last_ms = ?2, last_error = NULL, pending = NULL WHERE id = ?1",
        params![watch, now],
    )?;
    type Row = (i64, String, bool, Hops, i64);
    let known: Vec<Row> = c
        .prepare_cached(
            "SELECT id, dest, reached, hops, last_ms FROM routes WHERE watch_id = ?1 ORDER BY last_ms DESC, id DESC",
        )?
        .query_map([watch], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                hops_of(&r.get::<_, String>(3)?),
                r.get(4)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let store = |kind: &str, change: Option<String>| -> rusqlite::Result<()> {
        c.execute(
            "INSERT INTO routes(watch_id, dest, first_ms, last_ms, seen, reached, kind, change, hops) VALUES (?1, ?2, ?3, ?3, 1, ?4, ?5, ?6, ?7)",
            params![watch, dest, now, r.reached, kind, change, json(&r.path)],
        )?;
        c.execute(
            "DELETE FROM routes WHERE watch_id = ?1 AND id NOT IN (SELECT id FROM routes WHERE watch_id = ?1 ORDER BY last_ms DESC, id DESC LIMIT ?2)",
            params![watch, KEEP],
        )?;
        Ok(())
    };
    let Some((id, old_dest, reached, hops, _)) = known.first() else {
        return store("first", None);
    };
    if *old_dest != dest {
        return store(
            "address",
            Some(format!(
                "the name leads to another address now ({old_dest} before)"
            )),
        );
    }
    let Some(change) = difference(hops, *reached, &r.path, r.reached) else {
        let mut all = hops.clone();
        merge(&mut all, &r.path);
        c.execute(
            "UPDATE routes SET last_ms = ?2, seen = seen + 1, reached = MAX(reached, ?3), hops = ?4 WHERE id = ?1",
            params![id, now, r.reached, json(&all)],
        )?;
        return Ok(());
    };
    let confirmed = pending
        .and_then(|p| serde_json::from_str::<Pending>(&p).ok())
        .is_some_and(|p| difference(&p.hops, p.reached, &r.path, r.reached).is_none());
    if !confirmed {
        let p = Pending {
            hops: r.path,
            reached: r.reached,
        };
        c.execute(
            "UPDATE route_watches SET pending = ?2, due_ms = ?3 WHERE id = ?1",
            params![watch, json(&p), now + AGAIN_MS],
        )?;
        return Ok(());
    }
    let before = known[1..].iter().find(|k| {
        k.1 == dest
            && now - k.4 < ALTERNATE_MS
            && difference(&k.3, k.2, &r.path, r.reached).is_none()
    });
    match before {
        Some(_) => store(
            "alternate",
            Some("back on a path that was in use within the last day; the traffic alternates between paths".into()),
        ),
        None => store("changed", Some(change)),
    }
}

pub fn list(c: &Connection) -> rusqlite::Result<Vec<Watch>> {
    let mut out: Vec<Watch> = c
        .prepare(
            "SELECT w.id, w.agent_id, a.name, w.target, w.family, w.created_ms, w.last_ms, w.last_error, w.pending IS NOT NULL
             FROM route_watches w LEFT JOIN agents a ON a.id = w.agent_id ORDER BY w.id",
        )?
        .query_map([], |r| {
            Ok(Watch {
                id: r.get(0)?,
                source: r.get(1)?,
                source_name: r.get(2)?,
                target: r.get(3)?,
                family: family(r.get(4)?),
                created_ms: r.get(5)?,
                last_ms: r.get(6)?,
                last_error: r.get(7)?,
                unconfirmed: r.get(8)?,
                routes: Vec::new(),
            })
        })?
        .collect::<Result<_, _>>()?;
    for w in &mut out {
        w.routes = c
            .prepare_cached(
                "SELECT dest, first_ms, last_ms, seen, reached, kind, change, hops FROM routes WHERE watch_id = ?1 ORDER BY last_ms DESC, id DESC",
            )?
            .query_map([w.id], |r| {
                Ok(Route {
                    dest: r.get(0)?,
                    first_ms: r.get(1)?,
                    last_ms: r.get(2)?,
                    seen: r.get(3)?,
                    reached: r.get(4)?,
                    kind: r.get(5)?,
                    change: r.get(6)?,
                    hops: hops_of(&r.get::<_, String>(7)?),
                })
            })?
            .collect::<Result<_, _>>()?;
    }
    Ok(out)
}
