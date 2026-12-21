pub(super) const SCHEMA: &str = r"
PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;
PRAGMA synchronous = FULL;
CREATE TABLE IF NOT EXISTS cases (
    id INTEGER PRIMARY KEY,
    snapshot TEXT NOT NULL CHECK (json_valid(snapshot)),
    repo TEXT AS (json_extract(snapshot, '$.subject.repo')) STORED,
    number INTEGER AS (json_extract(snapshot, '$.subject.number')) STORED,
    state TEXT AS (json_extract(snapshot, '$.state')) STORED,
    current INTEGER NOT NULL DEFAULT 1,
    touched INTEGER NOT NULL,
    fence INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX IF NOT EXISTS latest ON cases(repo, number) WHERE current = 1;
CREATE INDEX IF NOT EXISTS queue ON cases(state, repo, id) WHERE current = 1;

CREATE TABLE IF NOT EXISTS deliveries (
    delivery TEXT PRIMARY KEY,
    fingerprint TEXT UNIQUE NOT NULL,
    received INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS offers (
    worker TEXT PRIMARY KEY,
    owner INTEGER NOT NULL,
    daily_claims INTEGER NOT NULL CHECK (daily_claims >= 0)
);

CREATE TABLE IF NOT EXISTS claims (
    id INTEGER PRIMARY KEY,
    case_id INTEGER NOT NULL REFERENCES cases(id),
    repo TEXT NOT NULL,
    worker TEXT NOT NULL,
    kind TEXT NOT NULL,
    started INTEGER NOT NULL,
    due INTEGER NOT NULL,
    finished INTEGER
);
CREATE INDEX IF NOT EXISTS by_worker ON claims(worker, started);
CREATE INDEX IF NOT EXISTS by_repo ON claims(repo, started);
CREATE INDEX IF NOT EXISTS due_claims ON claims(due) WHERE finished IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS active_worker ON claims(worker) WHERE finished IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS held_task ON claims(case_id, kind) WHERE finished IS NULL;

CREATE TABLE IF NOT EXISTS history (
    id INTEGER PRIMARY KEY,
    case_id INTEGER NOT NULL REFERENCES cases(id),
    at INTEGER NOT NULL,
    actor TEXT NOT NULL,
    action TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS by_case ON history(case_id);
PRAGMA user_version = 1;
";
