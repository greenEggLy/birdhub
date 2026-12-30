"""Shared AviList hierarchy and catalogue validation. No local overrides."""

import csv

RANKS = ("order", "family", "genus", "species")
EXPECTED = {"order": 45, "family": 250, "genus": 2379, "species": 11172}


def records(path):
    with path.open(encoding="utf-8", newline="") as f:
        yield from csv.DictReader(f, delimiter="\t")


def hierarchy(rows):
    """AviList sequence is ordered but not contiguous and may change across releases."""
    parents = {}
    last = 0
    for row in rows:
        rank, seq, name = row["rank"], int(row["seq"]), row["scientific"]
        level = RANKS.index(rank)
        parents = {k: v for k, v in parents.items() if RANKS.index(k) < level}
        if seq <= last or len(parents) != level:
            raise ValueError(f"Invalid hierarchy at {seq} {name}")
        parent = parents[RANKS[level - 1]][0] if level else None
        parents[rank] = seq, name
        if (
            row["order"] != parents["order"][1]
            or (level >= 1 and row["family"] != parents["family"][1])
            or (level == 3 and name.split()[0] != parents["genus"][1])
        ):
            raise ValueError(f"Parent mismatch at {seq} {name}")
        last = seq
        yield row, parent


def validate(db):
    counts = dict(db.execute("SELECT rank,count(*) FROM taxa GROUP BY rank"))
    if counts != EXPECTED:
        raise ValueError(f"Check release totals: {counts}")
    if (
        db.execute("PRAGMA integrity_check").fetchone()[0] != "ok"
        or db.execute("PRAGMA foreign_key_check").fetchall()
    ):
        raise ValueError("SQLite integrity check failed")
    if db.execute("SELECT count(*) FROM species").fetchone()[0] != counts["species"]:
        raise ValueError("Incomplete species paths")
    orphan = db.execute("""SELECT scientific FROM taxa t WHERE rank <> 'species'
                        AND NOT EXISTS(SELECT 1 FROM taxa c WHERE c.parent_seq=t.seq)""").fetchall()
    if orphan:
        raise ValueError(f"Empty branches: {orphan[:5]}")
    missing = db.execute("""SELECT avibase_id FROM species WHERE zh IS NOT NULL
        EXCEPT SELECT avibase_id FROM search_terms WHERE kind='initials'""").fetchall()
    if missing:
        raise ValueError(f"Missing initials for {missing[:5]}")
