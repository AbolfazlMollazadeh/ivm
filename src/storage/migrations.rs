//! Versioned schema migrations. Each migration runs in its own transaction
//! together with its `schema_migrations` row. Never edit a released migration;
//! add a new one.

#[derive(Debug, Clone, Copy)]
pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

pub const MIGRATIONS: &[Migration] = &[Migration {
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
}];
