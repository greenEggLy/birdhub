PRAGMA user_version = 1;

-- seq is only meaningful inside this release. Use avibase_id across releases.
CREATE TABLE taxa (
    seq          INTEGER PRIMARY KEY,
    rank         TEXT NOT NULL CHECK(rank IN ('order','family','genus','species')),
    parent_seq   INTEGER REFERENCES taxa(seq),
    scientific   TEXT NOT NULL,
    english      TEXT,
    zh           TEXT,
    avibase_id   TEXT UNIQUE,
    cornell_code TEXT UNIQUE,
    extinction   TEXT,
    UNIQUE(rank, scientific),
    CHECK((rank='species') = (avibase_id IS NOT NULL)),
    CHECK((rank='order') = (parent_seq IS NULL)),
    CHECK(parent_seq IS NULL OR parent_seq < seq)
);
CREATE INDEX children ON taxa(parent_seq, seq);

CREATE TABLE taxon_names (
    avibase_id TEXT NOT NULL REFERENCES taxa(avibase_id),
    language   TEXT NOT NULL CHECK(language IN ('zh','en','sci')),
    name       TEXT NOT NULL CHECK(length(name)>0),
    source     TEXT NOT NULL,
    match_type TEXT NOT NULL,
    is_primary INTEGER NOT NULL CHECK(is_primary IN (0,1)),
    PRIMARY KEY(avibase_id, language, name)
) WITHOUT ROWID;
CREATE UNIQUE INDEX preferred ON taxon_names(avibase_id,language) WHERE is_primary=1;

CREATE TABLE search_terms (
    term       TEXT NOT NULL CHECK(length(term)>0),
    avibase_id TEXT NOT NULL REFERENCES taxa(avibase_id),
    kind       TEXT NOT NULL,
    PRIMARY KEY(term, avibase_id, kind)
) WITHOUT ROWID;

CREATE TABLE distributions (
    avibase_id TEXT NOT NULL REFERENCES taxa(avibase_id),
    region     TEXT NOT NULL,
    source     TEXT NOT NULL,
    evidence   TEXT NOT NULL,
    PRIMARY KEY(avibase_id, region, source, evidence)
) WITHOUT ROWID;

CREATE TABLE metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;

-- NULL means no positive evidence was loaded for this species.
CREATE VIEW species AS
SELECT s.seq, s.avibase_id, s.scientific, s.english, s.zh, s.cornell_code, s.extinction,
       g.scientific AS genus, f.scientific AS family, o.scientific AS order_name,
       CASE WHEN EXISTS(SELECT 1 FROM distributions d
                        WHERE d.avibase_id=s.avibase_id AND d.region='CN') THEN 1 END AS in_china
FROM taxa s
JOIN taxa g ON s.parent_seq=g.seq
JOIN taxa f ON g.parent_seq=f.seq
JOIN taxa o ON f.parent_seq=o.seq
WHERE s.rank='species';
