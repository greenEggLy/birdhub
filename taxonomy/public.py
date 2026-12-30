"""Build the distributable catalogue exclusively from the pinned CC BY projection."""

import csv
import hashlib
import io
import sqlite3
import tempfile
from contextlib import closing
from pathlib import Path

from . import ROOT
from .core import hierarchy, validate
from .search import normalize

SOURCE = ROOT / "catalogue/avilist.tsv"
SHA256 = "55c569bfb3e4d5654534149d3b683aaeb0b4a909039d10bbbb5feb14e399e558"
OUTPUT = ROOT / ".cache/public/taxonomy.db"


def build(path=OUTPUT):
    # No updates in place: a reused SQLite file could contain old pages in its freelist.
    content = SOURCE.read_bytes()
    if hashlib.sha256(content).hexdigest() != SHA256:
        raise ValueError("Unrecognized AviList projection")
    rows = csv.DictReader(io.StringIO(content.decode("utf-8")), delimiter="\t")
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        new = Path(tmp) / "taxonomy.db"
        with closing(sqlite3.connect(new)) as db, db:
            db.execute("PRAGMA foreign_keys=ON")
            db.executescript(Path(__file__).with_name("schema.sql").read_text(encoding="utf-8"))
            db.executemany(
                "INSERT INTO metadata VALUES (?,?)",
                [
                    ("release", "AviList v2026 · English"),
                    ("source_sha256", SHA256),
                    ("source", "https://doi.org/10.2173/avilist.v2026"),
                    ("license", "© 2026 AviList Core Team · CC BY 4.0"),
                ],
            )
            for row, parent in hierarchy(rows):
                uid = row["avibase_id"] or None
                db.execute(
                    "INSERT INTO taxa VALUES (?,?,?,?,?,NULL,?,?,?)",
                    (
                        int(row["seq"]),
                        row["rank"],
                        parent,
                        row["scientific"],
                        row["english"] or None,
                        uid,
                        (row["code"] or None) if uid else None,
                        row["extinction"] or None,
                    ),
                )
                if uid:
                    for kind, key in (("en", "english"), ("sci", "scientific")):
                        name = row[key]
                        db.execute(
                            "INSERT INTO taxon_names VALUES (?,?,?,'avilist','original',1)",
                            (uid, kind, name),
                        )
                        db.execute(
                            "INSERT INTO search_terms VALUES (?,?,?)",
                            (normalize(name), uid, kind),
                        )
            validate(db)
        new.replace(path)


if __name__ == "__main__":
    build()
