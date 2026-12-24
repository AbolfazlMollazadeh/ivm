//! Versioned schema migrations. Each migration runs in its own transaction
//! together with its `schema_migrations` row. Never edit a released migration;
//! add a new one.

#[derive(Debug, Clone, Copy)]
pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "foundation",
        sql: r#"
CREATE TABLE observers (
    id TEXT PRIMARY KEY,
    label TEXT NOT NULL,
    scope TEXT NOT NULL CHECK (scope IN ('host', 'container')),
    host_identity TEXT,
    first_seen_ms INTEGER NOT NULL,
    last_seen_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE observations (
    id INTEGER PRIMARY KEY,
    observer_id TEXT NOT NULL REFERENCES observers(id) ON DELETE RESTRICT,
    task_id TEXT NOT NULL,
    subject TEXT NOT NULL,
    kind TEXT NOT NULL,
    observed_at_ms INTEGER NOT NULL,
    scheduled_slot INTEGER NOT NULL CHECK (scheduled_slot >= 0),
    value REAL,
    missing_reason TEXT,
    unit TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK (outcome IN ('ok', 'failed', 'unavailable', 'timed_out')),
    duration_ms INTEGER NOT NULL CHECK (duration_ms >= 0),
    source TEXT NOT NULL,
    boot_id TEXT,
    -- exactly one of value / missing_reason; a missing value always has a reason
    CHECK ((value IS NULL) <> (missing_reason IS NULL)),
    -- a successful outcome always carries a value
    CHECK (outcome <> 'ok' OR value IS NOT NULL)
) STRICT;

CREATE INDEX observations_kind_subject_time ON observations(kind, subject, observed_at_ms);
CREATE INDEX observations_time ON observations(observed_at_ms);

CREATE TABLE secrets (
    id TEXT PRIMARY KEY,
    purpose TEXT NOT NULL,
    key_version INTEGER NOT NULL,
    nonce BLOB NOT NULL,
    ciphertext BLOB NOT NULL,
    created_ms INTEGER NOT NULL,
    rotated_ms INTEGER
) STRICT;

CREATE TABLE audit (
    id INTEGER PRIMARY KEY,
    at_ms INTEGER NOT NULL,
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    subject TEXT,
    outcome TEXT NOT NULL
) STRICT;
"#,
    },
    Migration {
        version: 2,
        name: "auth_and_sessions",
        sql: r#"
-- One administrator, one PIN verifier (A01). Argon2id PHC string only.
CREATE TABLE auth_verifier (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    phc TEXT NOT NULL,
    pepper_version INTEGER NOT NULL,
    -- bumped on every PIN change/reset; sessions of older generations are invalid
    generation INTEGER NOT NULL,
    updated_ms INTEGER NOT NULL
) STRICT;

-- Login attempts for persistent rate limits (A02). 'pending' rows reserve
-- budget before hashing; rows left 'pending' by a crash count as failures.
CREATE TABLE auth_attempts (
    id INTEGER PRIMARY KEY,
    at_ms INTEGER NOT NULL,
    source TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('pending', 'failed', 'malformed', 'succeeded', 'cleared'))
) STRICT;
CREATE INDEX auth_attempts_time ON auth_attempts(at_ms);
CREATE INDEX auth_attempts_source_time ON auth_attempts(source, at_ms);

-- Opaque sessions: only SHA-256 hashes of the token and CSRF token are stored.
CREATE TABLE sessions (
    token_hash BLOB PRIMARY KEY,
    csrf_hash BLOB NOT NULL,
    generation INTEGER NOT NULL,
    issued_ms INTEGER NOT NULL,
    last_seen_ms INTEGER NOT NULL,
    absolute_end_ms INTEGER NOT NULL,
    source TEXT NOT NULL
) STRICT;
CREATE INDEX sessions_issued ON sessions(issued_ms);
"#,
    },
    Migration {
        version: 3,
        name: "history_targets_checks",
        sql: r#"
-- Metric series dictionary and compact raw samples (M01, M03).
CREATE TABLE series (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL,
    subject TEXT NOT NULL,
    unit TEXT NOT NULL,
    source TEXT NOT NULL,
    UNIQUE (kind, subject)
) STRICT;

CREATE TABLE samples (
    series_id INTEGER NOT NULL REFERENCES series(id) ON DELETE CASCADE,
    ts_ms INTEGER NOT NULL,
    value REAL,
    reason TEXT,
    PRIMARY KEY (series_id, ts_ms),
    CHECK ((value IS NULL) <> (reason IS NULL))
) STRICT, WITHOUT ROWID;
CREATE INDEX samples_time ON samples(ts_ms);

-- Rollups keep counts and denominators, never only averages (M03).
CREATE TABLE rollups (
    series_id INTEGER NOT NULL REFERENCES series(id) ON DELETE CASCADE,
    bucket_s INTEGER NOT NULL CHECK (bucket_s IN (300, 3600)),
    bucket_start_ms INTEGER NOT NULL,
    n INTEGER NOT NULL,
    n_missing INTEGER NOT NULL,
    sum REAL,
    min REAL,
    max REAL,
    PRIMARY KEY (series_id, bucket_s, bucket_start_ms)
) STRICT, WITHOUT ROWID;

CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

-- Operator-approved destinations (M02). No discovery, no scanning.
CREATE TABLE targets (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    grp TEXT NOT NULL CHECK (grp IN ('domestic', 'international', 'custom')),
    protocol TEXT NOT NULL CHECK (protocol IN ('icmp', 'tcp', 'dns', 'http', 'https')),
    host TEXT NOT NULL,
    port INTEGER,
    path TEXT,
    expect TEXT,
    families TEXT NOT NULL CHECK (families IN ('v4', 'v6', 'both')),
    interval_s INTEGER NOT NULL CHECK (interval_s BETWEEN 10 AND 3600),
    timeout_ms INTEGER NOT NULL CHECK (timeout_ms BETWEEN 100 AND 30000),
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    approved_at_ms INTEGER NOT NULL,
    created_ms INTEGER NOT NULL
) STRICT;

-- Schedule history so eligibility is recomputed when the interval changes.
CREATE TABLE target_schedule (
    target_id INTEGER NOT NULL REFERENCES targets(id) ON DELETE CASCADE,
    interval_s INTEGER NOT NULL,
    enabled INTEGER NOT NULL,
    effective_from_ms INTEGER NOT NULL,
    PRIMARY KEY (target_id, effective_from_ms)
) STRICT;

-- One final outcome per scheduled slot and address family. 'unknown' means
-- the collector could not produce a target result (no denominator).
CREATE TABLE check_results (
    target_id INTEGER NOT NULL REFERENCES targets(id) ON DELETE CASCADE,
    family TEXT NOT NULL CHECK (family IN ('v4', 'v6')),
    slot_start_ms INTEGER NOT NULL,
    ts_ms INTEGER NOT NULL,
    outcome TEXT NOT NULL CHECK (outcome IN ('ok', 'failed', 'unknown')),
    stage TEXT NOT NULL,
    reason TEXT,
    latency_ms REAL,
    rtt_min_ms REAL,
    rtt_avg_ms REAL,
    rtt_max_ms REAL,
    jitter_ms REAL,
    sent INTEGER,
    received INTEGER,
    detail TEXT,
    PRIMARY KEY (target_id, family, slot_start_ms)
) STRICT, WITHOUT ROWID;
CREATE INDEX check_results_time ON check_results(ts_ms);

CREATE TABLE maintenance (
    id INTEGER PRIMARY KEY,
    start_ms INTEGER NOT NULL,
    end_ms INTEGER NOT NULL CHECK (end_ms > start_ms),
    note TEXT NOT NULL
) STRICT;
"#,
    },
    Migration {
        version: 4,
        name: "panel_connections",
        sql: r#"
-- One read-only connection per remote VPN panel (S03, P01). Credentials live
-- in the sealed secret store under `secret_id`; nothing secret is stored here.
CREATE TABLE panels (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL,
    name TEXT NOT NULL UNIQUE,
    base_url TEXT NOT NULL,
    auth TEXT NOT NULL CHECK (auth IN ('password', 'token')),
    secret_id TEXT NOT NULL,
    ca_pem TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    interval_s INTEGER NOT NULL CHECK (interval_s BETWEEN 30 AND 3600),
    created_ms INTEGER NOT NULL,
    verified_version TEXT
) STRICT;

-- Every read attempt. A failed read keeps the last good snapshot in place
-- (`snapshot` is NULL on failure) so stale values stay visible with their age.
CREATE TABLE panel_reads (
    panel_id INTEGER NOT NULL REFERENCES panels(id) ON DELETE CASCADE,
    ts_ms INTEGER NOT NULL,
    ok INTEGER NOT NULL CHECK (ok IN (0, 1)),
    error_kind TEXT,
    detail TEXT,
    latency_ms REAL,
    snapshot TEXT,
    PRIMARY KEY (panel_id, ts_ms)
) STRICT, WITHOUT ROWID;
CREATE INDEX panel_reads_time ON panel_reads(ts_ms);
"#,
    },
    Migration {
        version: 5,
        name: "subscriptions_and_settings",
        sql: r#"
-- Subscription feeds (V01). The source URL is sealed in the secret store
-- (`secret_id`); `host_hint` is the masked host only.
CREATE TABLE subscriptions (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    secret_id TEXT NOT NULL,
    host_hint TEXT NOT NULL,
    interval_s INTEGER NOT NULL CHECK (interval_s BETWEEN 300 AND 86400),
    test_interval_s INTEGER NOT NULL CHECK (test_interval_s BETWEEN 60 AND 86400),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_ms INTEGER NOT NULL,
    last_fetch_ms INTEGER,
    last_ok_ms INTEGER,
    last_error TEXT,
    last_format TEXT,
    parse_issues INTEGER NOT NULL DEFAULT 0,
    duplicates INTEGER NOT NULL DEFAULT 0
) STRICT;

-- Configurations by opaque identity; material sealed under `secret_id`.
-- Removed items keep their history until retention (`removed_ms`).
CREATE TABLE sub_configs (
    id TEXT PRIMARY KEY,
    sub_id INTEGER NOT NULL REFERENCES subscriptions(id) ON DELETE CASCADE,
    family TEXT NOT NULL,
    transport TEXT NOT NULL,
    secret_id TEXT NOT NULL,
    first_seen_ms INTEGER NOT NULL,
    last_seen_ms INTEGER NOT NULL,
    removed_ms INTEGER
) STRICT;
CREATE INDEX sub_configs_sub ON sub_configs(sub_id);

CREATE TABLE config_tests (
    config_id TEXT NOT NULL REFERENCES sub_configs(id) ON DELETE CASCADE,
    ts_ms INTEGER NOT NULL,
    outcome TEXT NOT NULL,
    stage INTEGER NOT NULL,
    reason TEXT NOT NULL,
    resolve_ms REAL,
    connect_ms REAL,
    handshake_ms REAL,
    request_ms REAL,
    cert_unverified INTEGER NOT NULL DEFAULT 0,
    engine TEXT NOT NULL,
    bound TEXT,
    PRIMARY KEY (config_id, ts_ms)
) STRICT, WITHOUT ROWID;
CREATE INDEX config_tests_time ON config_tests(ts_ms);

-- Operator settings edited from the web panel (test destination, alert
-- thresholds, Telegram…). Values are JSON; secrets never go here.
CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_ms INTEGER NOT NULL
) STRICT;
"#,
    },
    Migration {
        version: 6,
        name: "incidents_and_outbox",
        sql: r#"
-- Durable incidents (N01). One open row per key at most.
CREATE TABLE incidents (
    id INTEGER PRIMARY KEY,
    key TEXT NOT NULL,
    rule TEXT NOT NULL,
    resource TEXT NOT NULL,
    severity TEXT NOT NULL CHECK (severity IN ('info', 'warning', 'critical')),
    state TEXT NOT NULL CHECK (state IN ('open', 'resolved')),
    opened_ms INTEGER NOT NULL,
    resolved_ms INTEGER,
    open_evidence TEXT NOT NULL,
    last_evidence TEXT NOT NULL,
    recover_evidence TEXT,
    ack_ms INTEGER,
    silence_until_ms INTEGER,
    policy_version INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX incidents_open_key ON incidents(key) WHERE state = 'open';
CREATE INDEX incidents_time ON incidents(opened_ms);

-- Bounded notification outbox (N04).
CREATE TABLE outbox (
    id INTEGER PRIMARY KEY,
    event_id TEXT NOT NULL UNIQUE,
    incident_id INTEGER REFERENCES incidents(id) ON DELETE SET NULL,
    kind TEXT NOT NULL,
    created_ms INTEGER NOT NULL,
    payload TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('pending', 'delivered', 'expired', 'uncertain', 'failed', 'dropped', 'grouped')),
    attempts INTEGER NOT NULL DEFAULT 0,
    next_ms INTEGER NOT NULL,
    last_error TEXT,
    delivered_ms INTEGER
) STRICT;
CREATE INDEX outbox_pending ON outbox(state, next_ms);
"#,
    },
    Migration {
        version: 7,
        name: "generic_panel_mapping",
        sql: r#"
-- T13: the reviewed declarative mapping of a generic panel (not secret).
ALTER TABLE panels ADD COLUMN spec TEXT;
"#,
    },
    Migration {
        version: 8,
        name: "config_names",
        sql: r#"
-- rc.3: the configuration's display name (its share-link remark).
ALTER TABLE sub_configs ADD COLUMN name TEXT;
"#,
    },
    Migration {
        version: 9,
        name: "node_samples_and_feed_history",
        sql: r#"
-- rc.3: one row per node per successful panel read, for node history and
-- incident inspection. Rates are bytes per second as the panel reports
-- them; NULL means not reported (never zero). Node ids are the panel's own,
-- scoped to the panel.
CREATE TABLE node_samples (
    panel_id INTEGER NOT NULL REFERENCES panels(id) ON DELETE CASCADE,
    node_id TEXT NOT NULL,
    ts_ms INTEGER NOT NULL,
    state TEXT NOT NULL,
    down_bps REAL,
    up_bps REAL,
    cpu_pct REAL,
    mem_used REAL,
    mem_total REAL,
    PRIMARY KEY (panel_id, node_id, ts_ms)
) STRICT, WITHOUT ROWID;
CREATE INDEX node_samples_time ON node_samples(ts_ms);
-- Existing history: every stored snapshot already lists its nodes.
INSERT OR IGNORE INTO node_samples(panel_id, node_id, ts_ms, state, down_bps, up_bps, cpu_pct, mem_used, mem_total)
SELECT r.panel_id, CAST(json_extract(n.value, '$.id') AS TEXT), r.ts_ms,
       COALESCE(json_extract(n.value, '$.state'), 'unknown'),
       json_extract(n.value, '$.down_bps'), json_extract(n.value, '$.up_bps'),
       json_extract(n.value, '$.cpu_pct'), json_extract(n.value, '$.mem_used'),
       json_extract(n.value, '$.mem_total')
FROM panel_reads r, json_each(r.snapshot, '$.node_list') n
WHERE r.ok = 1 AND r.snapshot IS NOT NULL AND json_valid(r.snapshot)
  AND json_extract(n.value, '$.id') IS NOT NULL;

-- Every subscription refresh attempt, for feed health over time.
CREATE TABLE sub_fetches (
    sub_id INTEGER NOT NULL REFERENCES subscriptions(id) ON DELETE CASCADE,
    ts_ms INTEGER NOT NULL,
    ok INTEGER NOT NULL CHECK (ok IN (0, 1)),
    configs INTEGER,
    parse_issues INTEGER,
    error TEXT,
    PRIMARY KEY (sub_id, ts_ms)
) STRICT, WITHOUT ROWID;
"#,
    },
    Migration {
        version: 10,
        name: "udp_monitors",
        sql: r#"
-- rc.3: UDP monitors (validated request/reply). SQLite cannot alter a CHECK
-- constraint, so the table is rebuilt (foreign keys are off during
-- migrations and verified with foreign_key_check before commit).
CREATE TABLE targets_new (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    grp TEXT NOT NULL CHECK (grp IN ('domestic', 'international', 'custom')),
    protocol TEXT NOT NULL CHECK (protocol IN ('icmp', 'tcp', 'udp', 'dns', 'http', 'https')),
    host TEXT NOT NULL,
    port INTEGER,
    path TEXT,
    expect TEXT,
    families TEXT NOT NULL CHECK (families IN ('v4', 'v6', 'both')),
    interval_s INTEGER NOT NULL CHECK (interval_s BETWEEN 10 AND 3600),
    timeout_ms INTEGER NOT NULL CHECK (timeout_ms BETWEEN 100 AND 30000),
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    approved_at_ms INTEGER NOT NULL,
    created_ms INTEGER NOT NULL
) STRICT;
INSERT INTO targets_new SELECT id, name, grp, protocol, host, port, path, expect, families, interval_s, timeout_ms, enabled, approved_at_ms, created_ms FROM targets;
DROP TABLE targets;
ALTER TABLE targets_new RENAME TO targets;
"#,
    },
    Migration {
        version: 11,
        name: "node_locations",
        sql: r#"
-- 1.0: an operator's country override for a panel node. Without a row the
-- country comes from the node's own IP (offline GeoIP) or is unknown.
CREATE TABLE node_locations (
    panel_id INTEGER NOT NULL REFERENCES panels(id) ON DELETE CASCADE,
    node_id TEXT NOT NULL,
    country TEXT NOT NULL CHECK (length(country) = 2 AND country = upper(country)),
    updated_ms INTEGER NOT NULL,
    PRIMARY KEY (panel_id, node_id)
) STRICT;
"#,
    },
    Migration {
        version: 12,
        name: "agents",
        sql: r#"
-- 1.0: remote server agents. An agent pairs with a one-time code (stored as a
-- SHA-256 hash, expiring) and then authenticates with its own random token,
-- also stored only as a hash. Revoking an agent deletes its row, its samples
-- and the network checks assigned to it.
CREATE TABLE agents (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    token_hash BLOB NOT NULL UNIQUE,
    hostname TEXT,
    version TEXT,
    last_addr TEXT,
    created_ms INTEGER NOT NULL,
    last_seen_ms INTEGER
) STRICT;
CREATE TABLE agent_pairings (
    code_hash BLOB PRIMARY KEY,
    name TEXT NOT NULL,
    created_ms INTEGER NOT NULL,
    expires_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE agent_samples (
    agent_id INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    ts_ms INTEGER NOT NULL,
    cpu_pct REAL,
    mem_pct REAL,
    disk_pct REAL,
    swap_pct REAL,
    load1 REAL,
    rx_bps REAL,
    tx_bps REAL,
    uptime_s INTEGER,
    PRIMARY KEY (agent_id, ts_ms)
) STRICT, WITHOUT ROWID;
-- A network check runs on the Mother server (NULL) or on one agent.
ALTER TABLE targets ADD COLUMN agent_id INTEGER REFERENCES agents(id) ON DELETE CASCADE;
"#,
    },
    Migration {
        version: 13,
        name: "node_addresses",
        sql: r#"
-- 1.0: an operator may give a node's address when the panel does not report
-- one (PasarGuard lists addresses only next to node API keys, which IVM never
-- reads). The row may now carry an address, a country, or both.
CREATE TABLE node_locations_new (
    panel_id INTEGER NOT NULL REFERENCES panels(id) ON DELETE CASCADE,
    node_id TEXT NOT NULL,
    country TEXT CHECK (country IS NULL OR (length(country) = 2 AND country = upper(country))),
    address TEXT CHECK (address IS NULL OR (length(address) BETWEEN 1 AND 255)),
    updated_ms INTEGER NOT NULL,
    PRIMARY KEY (panel_id, node_id),
    CHECK (country IS NOT NULL OR address IS NOT NULL)
) STRICT;
INSERT INTO node_locations_new(panel_id, node_id, country, updated_ms)
    SELECT panel_id, node_id, country, updated_ms FROM node_locations;
DROP TABLE node_locations;
ALTER TABLE node_locations_new RENAME TO node_locations;
"#,
    },
    Migration {
        version: 14,
        name: "probe_engine",
        sql: r#"
-- 1.0.7: TLS and QUIC monitors. The type is checked by the program, so a
-- new one needs no table rebuild. `options` holds per-protocol settings.
-- AUTOINCREMENT: a node may still measure a deleted monitor, so its number must
-- never belong to a new one. The same holds for diagnostics and nodes.
CREATE TABLE targets_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    grp TEXT NOT NULL CHECK (grp IN ('domestic', 'international', 'custom')),
    protocol TEXT NOT NULL CHECK (length(protocol) BETWEEN 1 AND 20),
    host TEXT NOT NULL,
    port INTEGER,
    path TEXT,
    expect TEXT,
    families TEXT NOT NULL CHECK (families IN ('v4', 'v6', 'both')),
    interval_s INTEGER NOT NULL CHECK (interval_s BETWEEN 10 AND 3600),
    timeout_ms INTEGER NOT NULL CHECK (timeout_ms BETWEEN 100 AND 30000),
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    approved_at_ms INTEGER NOT NULL,
    created_ms INTEGER NOT NULL,
    agent_id INTEGER REFERENCES agents(id) ON DELETE CASCADE,
    options TEXT NOT NULL DEFAULT '{}'
) STRICT;
INSERT INTO targets_new SELECT id, name, grp, protocol, host, port, path, expect, families, interval_s, timeout_ms, enabled, approved_at_ms, created_ms, agent_id, '{}' FROM targets;
DROP TABLE targets;
ALTER TABLE targets_new RENAME TO targets;
CREATE TABLE agents_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    token_hash BLOB NOT NULL UNIQUE,
    hostname TEXT,
    version TEXT,
    last_addr TEXT,
    created_ms INTEGER NOT NULL,
    last_seen_ms INTEGER,
    -- Orderly stops, crashes, clock difference and last interruption (JSON).
    life TEXT
) STRICT;
INSERT INTO agents_new SELECT id, name, token_hash, hostname, version, last_addr, created_ms, last_seen_ms, NULL FROM agents;
DROP TABLE agents;
ALTER TABLE agents_new RENAME TO agents;
-- Named numbers of a check (phases, certificate days) as JSON.
ALTER TABLE check_results ADD COLUMN facts TEXT;
-- Deletion and rollups seek by series and monitor. These took a third of the
-- space of the history.
DROP INDEX samples_time;
DROP INDEX check_results_time;
-- Further server metrics of a node as JSON: missing stays missing.
ALTER TABLE agent_samples ADD COLUMN extra TEXT;

-- Diagnoses, run on request. agent_id NULL: the Mother.
CREATE TABLE diagnostics (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    agent_id INTEGER REFERENCES agents(id) ON DELETE CASCADE,
    target_id INTEGER REFERENCES targets(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    subject TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('queued', 'running', 'done', 'failed')),
    params TEXT NOT NULL,
    result TEXT,
    created_ms INTEGER NOT NULL,
    finished_ms INTEGER
) STRICT;

-- Usual latency and jitter of a monitor, recomputed every half hour.
CREATE TABLE baselines (
    target_id INTEGER NOT NULL REFERENCES targets(id) ON DELETE CASCADE,
    family TEXT NOT NULL,
    computed_ms INTEGER NOT NULL,
    checks INTEGER NOT NULL,
    ms REAL NOT NULL,
    ms_spread REAL NOT NULL,
    jitter_ms REAL,
    jitter_spread REAL,
    PRIMARY KEY (target_id, family)
) STRICT, WITHOUT ROWID;

-- What a feed says about its own validity (Subscription-Userinfo header).
ALTER TABLE subscriptions ADD COLUMN used_bytes INTEGER;
ALTER TABLE subscriptions ADD COLUMN total_bytes INTEGER;
ALTER TABLE subscriptions ADD COLUMN expire_ms INTEGER;
-- Configurations of one feed on the same server share the number of the
-- first one; the server itself stays sealed.
ALTER TABLE sub_configs ADD COLUMN server_group TEXT;

-- An incident explained by a wider one, and the explanation itself (JSON).
ALTER TABLE incidents ADD COLUMN parent_id INTEGER;
ALTER TABLE incidents ADD COLUMN explanation TEXT;
-- The node that measured it, by display name; NULL is this server.
ALTER TABLE incidents ADD COLUMN source TEXT;
"#,
    },
    Migration {
        version: 15,
        name: "six_monitor_types",
        sql: r#"
-- 1.0.7 runs six monitor types: ICMP, TCP, UDP, DNS, HTTP and HTTPS. Preview
-- builds could store others (TLS, QUIC) and extra settings. Such a monitor
-- is paused, never converted or deleted: its settings and history stay, and
-- the operator edits it into a supported type or deletes it.
INSERT INTO target_schedule(target_id, interval_s, enabled, effective_from_ms)
    SELECT id, interval_s, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER) FROM targets
    WHERE enabled = 1 AND (protocol NOT IN ('icmp', 'tcp', 'udp', 'dns', 'http', 'https') OR options <> '{}');
UPDATE targets SET enabled = 0
    WHERE protocol NOT IN ('icmp', 'tcp', 'udp', 'dns', 'http', 'https') OR options <> '{}';
-- Results of the removed diagnosis pages; network tests are repeated on demand.
DELETE FROM diagnostics;

-- Routes the operator follows, and the paths seen on each.
CREATE TABLE route_watches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    agent_id INTEGER REFERENCES agents(id) ON DELETE CASCADE,
    target TEXT NOT NULL,
    family TEXT CHECK (family IN ('v4', 'v6')),
    created_ms INTEGER NOT NULL,
    due_ms INTEGER NOT NULL,
    last_ms INTEGER,
    last_error TEXT,
    -- A different path that waits for its confirmation (JSON).
    pending TEXT
) STRICT;
CREATE TABLE routes (
    id INTEGER PRIMARY KEY,
    watch_id INTEGER NOT NULL REFERENCES route_watches(id) ON DELETE CASCADE,
    dest TEXT NOT NULL,
    first_ms INTEGER NOT NULL,
    last_ms INTEGER NOT NULL,
    seen INTEGER NOT NULL,
    reached INTEGER NOT NULL,
    kind TEXT NOT NULL,
    change TEXT,
    hops TEXT NOT NULL
) STRICT;
CREATE INDEX routes_watch ON routes(watch_id, last_ms);
"#,
    },
];
