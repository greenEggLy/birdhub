"""Read-only reference queries. The desktop app can run the same parameterized SQL."""

import json
import sqlite3
import unicodedata
from pathlib import Path

from . import CATALOGUE


def normalize(text: str) -> str:
    text = unicodedata.normalize("NFKC", text).casefold().replace("u:", "v")
    for vowel in "üǖǘǚǜ":
        text = text.replace(vowel, "v")
    return "".join(ch for ch in unicodedata.normalize("NFD", text) if ch.isalnum())


def connect(path: Path = CATALOGUE) -> sqlite3.Connection:
    db = sqlite3.connect(path.resolve().as_uri() + "?mode=ro", uri=True)
    db.row_factory = sqlite3.Row
    return db


_SEARCH = """
WITH best AS (
    SELECT avibase_id,
           min(CASE WHEN term=:q THEN 0 WHEN instr(term,:q)=1 THEN 1 ELSE 2 END) AS score
    FROM search_terms
    WHERE instr(term,:q)>0
    GROUP BY avibase_id
), recent AS (
    SELECT value AS avibase_id, min(key) AS position
    FROM json_each(:recent) GROUP BY value
)
SELECT s.*, b.score FROM best b
JOIN species s ON s.avibase_id=b.avibase_id
LEFT JOIN recent r ON r.avibase_id=b.avibase_id
WHERE (:cn=0 OR s.in_china=1)
  AND (:collected IS NULL OR s.avibase_id IN (SELECT value FROM json_each(:collected)))
ORDER BY b.score, s.in_china DESC, r.position IS NULL, r.position, s.seq
LIMIT :limit
"""


def search(db, text, *, limit=15, china_only=False, collected=None, recent=()):
    """None selects the world list. An empty collected set selects no species."""
    term = normalize(text)
    if not term or limit < 1:
        return []
    return db.execute(
        _SEARCH,
        {
            "q": term,
            "limit": limit,
            "cn": int(china_only),
            "collected": None if collected is None else json.dumps(list(collected)),
            "recent": json.dumps(list(recent)),
        },
    ).fetchall()


def children(db, parent=None, *, collected=None, china_only=False):
    """Immediate children with descendant species counts. None as parent lists orders."""
    return db.execute(
        """
        WITH RECURSIVE branch(root, seq) AS (
            SELECT seq, seq FROM taxa WHERE parent_seq IS :parent
            UNION ALL
            SELECT b.root, t.seq FROM branch b JOIN taxa t ON t.parent_seq=b.seq
        )
        SELECT t.*, count(*) AS species_count
        FROM branch b JOIN taxa t ON b.root=t.seq
        JOIN species s ON b.seq=s.seq
        WHERE (:cn=0 OR s.in_china=1)
          AND (:collected IS NULL OR s.avibase_id IN (SELECT value FROM json_each(:collected)))
        GROUP BY t.seq ORDER BY t.seq
    """,
        {
            "parent": parent,
            "cn": int(china_only),
            "collected": None if collected is None else json.dumps(list(collected)),
        },
    ).fetchall()
