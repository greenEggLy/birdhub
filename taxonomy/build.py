"""Build the local SQLite catalogue from pinned data; no API calls or credentials."""

import csv
import hashlib
import json
import os
import re
import sqlite3
import tempfile
from collections import Counter, defaultdict
from pathlib import Path

import pypinyin

from . import DATA, INPUTS
from .core import hierarchy, records, validate
from .names import preferred, split_zh, terms_for
from .search import normalize

RULES = DATA / "rules.json"


def index(rows, key):
    result = {}
    for row in rows:
        value = row[key]
        if not value or value in result:
            raise ValueError(f"Empty or repeated {key}: {value!r}")
        result[value] = row
    return result


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def check_sources(inputs):
    manifest = json.loads((inputs / "manifest.json").read_bytes())
    for name in (
        "avilist.tsv",
        "ebird.tsv",
        "ioc.tsv",
        "avibase-cn.tsv",
        "cbr.tsv",
        "birdreport.tsv",
    ):
        if sha256(inputs / name) != manifest[name]["sha256"]:
            raise ValueError(f"Source digest mismatch: {name}")
    return manifest


def china_crosswalk(avi, ebird, cn_codes, rules):
    """Only known eBird codes or explicit, reviewed mappings grant CN priority."""
    direct = {r["code"]: uid for uid, r in avi.items() if r["code"]}
    extra = rules["cn_crosswalk"]
    if set(cn_codes) - direct.keys() != extra.keys():
        raise ValueError("Unresolved or stale China checklist crosswalk")
    matches = defaultdict(list)
    for code in cn_codes:
        uid = direct.get(code) or extra[code]
        if uid not in avi or code not in ebird:
            raise ValueError(f"Unknown code or species in CN crosswalk: {code}")
        matches[uid].append(code)
    return matches


def aliases(row, custom, ebird, ioc, evidence, rules):
    for alias in custom.get("aliases", []):
        yield alias, "birdhub", "manual"
    if row["code"]:
        for alias in split_zh(ebird[row["code"]]["zh"]):
            yield alias, "ebird", "code_alias"
    if row["scientific"] in ioc:
        yield ioc[row["scientific"]], "ioc", "scientific_candidate"
    for code in evidence:
        if code in rules["cn_crosswalk"]:
            for alias in split_zh(ebird[code]["zh"]):
                yield alias, "ebird", "cn_crosswalk"


def load_taxa(db, inputs, rules, reviews):
    rows = list(records(inputs / "avilist.tsv"))
    avi = index((r for r in rows if r["rank"] == "species"), "avibase_id")
    ebird = index(records(inputs / "ebird.tsv"), "code")
    ioc = {k: r["zh"] for k, r in index(records(inputs / "ioc.tsv"), "scientific").items()}
    cbr = index(records(inputs / "cbr.tsv"), "scientific")
    regional = index(records(inputs / "birdreport.tsv"), "scientific")
    cn_codes = index(records(inputs / "avibase-cn.tsv"), "code")
    china = china_crosswalk(avi, ebird, cn_codes, rules)
    if rules["species"].keys() - avi.keys():
        raise ValueError("A manual rule references an unknown Avibase ID")
    if rules["higher_names"].keys() - {r["scientific"] for r in rows if r["rank"] != "species"}:
        raise ValueError("Unknown higher taxon in rules")
    primary = {}
    owner = defaultdict(set)
    for uid, row in avi.items():
        if not re.fullmatch("avibase-[0-9A-F]{8}", uid):
            raise ValueError(f"Invalid Avibase ID: {uid}")
        primary[uid] = preferred(row, ebird, ioc, rules["species"].get(uid, {}))
        zh, source, method = primary[uid]
        if zh:
            owner[zh].add(uid)
        if method in ("scientific_candidate", "code_variant") or not zh:
            reviews.append((method or "missing_zh", uid, row["scientific"], zh or ""))
    for row, parent in hierarchy(rows):
        rank, name = row["rank"], row["scientific"]
        uid = row["avibase_id"] or None
        if uid:
            zh = primary[uid][0]
        elif rank == "family" and name in cbr:
            zh = cbr[name]["zh"]
        else:
            zh = rules["higher_names"].get(name)
        db.execute(
            "INSERT INTO taxa VALUES (?,?,?,?,?,?,?,?,?)",
            (
                int(row["seq"]),
                rank,
                parent,
                name,
                row["english"] or None,
                zh,
                uid,
                (row["code"] or None) if uid else None,
                row["extinction"] or None,
            ),
        )

    for uid, row in avi.items():
        name, code = row["scientific"], row["code"]
        custom = rules["species"].get(uid, {})
        zh, source, method = primary[uid]
        names = {
            ("sci", name): ("avilist", "original", 1),
            ("en", row["english"]): ("avilist", "original", 1),
        }
        if zh:
            names["zh", zh] = (source, method, 1)
            if len(owner[zh]) > 1:
                reviews.append(("shared_zh", uid, name, zh))

        for label, origin, match in aliases(row, custom, ebird, ioc, china.get(uid, ()), rules):
            if label != zh and label in owner:
                reviews.append(("alias_conflict", uid, name, label))
                continue
            names.setdefault(("zh", label), (origin, match, 0))

        for evidence in china.get(uid, ()):
            db.execute(
                "INSERT INTO distributions VALUES (?, 'CN', 'avibase-cn', ?)", (uid, evidence)
            )

        # A historical national list can refer to a broader, pre-split taxon.
        # Require both scientific and Chinese name agreement before using it.
        if name in cbr:
            local = cbr.pop(name)["zh"]
            if ("zh", local) in names and (code or uid in china):
                db.execute("INSERT INTO distributions VALUES (?, 'CN', 'cbr', ?)", (uid, name))
            else:
                reviews.append(("cbr_name", uid, name, local))

        # Regional synonyms aid search only. They do not grant CN status.
        local = regional.get(name)
        if local and normalize(local["english"]) == normalize(row["english"]):
            label = local["zh"]
            if label != zh and label in owner:
                reviews.append(("regional_conflict", uid, name, label))
            else:
                names.setdefault(("zh", label), ("birdreport", "scientific_english", 0))

        terms = set()
        for (language, label), (origin, match, main) in names.items():
            db.execute(
                "INSERT INTO taxon_names VALUES (?,?,?,?,?,?)",
                (uid, language, label, origin, match, main),
            )
            override = custom.get("pinyin") if language == "zh" and main else None
            for term, kind in terms_for(label, language, rules, override):
                terms.add((term, kind))
        db.executemany(
            "INSERT INTO search_terms VALUES (?,?,?)",
            ((term, uid, kind) for term, kind in sorted(terms)),
        )

    for name, record in cbr.items():
        if record["rank"] == "species":
            reviews.append(("cbr_taxonomy", "", name, record["zh"]))

    # Different sources sometimes give the same older name to two split species.
    # Return both distinct choices and keep them visible for human review.
    for uid, scientific, alias in db.execute("""
        SELECT n.avibase_id, t.scientific, n.name
        FROM taxon_names n JOIN taxa t USING(avibase_id)
        WHERE n.language='zh' AND n.is_primary=0 AND n.name IN (
            SELECT name FROM taxon_names WHERE language='zh'
            GROUP BY name HAVING count(*)>1
        )
    """):
        reviews.append(("shared_alias", uid, scientific, alias))


def report(db, reviews, out):
    stats = {}
    for key, sql in {
        "ranks": "SELECT rank,count(*) FROM taxa GROUP BY rank",
        "zh_by_rank": "SELECT rank,count(zh) FROM taxa GROUP BY rank",
        "primary_zh": "SELECT match_type,count(*) FROM taxon_names WHERE is_primary AND language='zh' GROUP BY match_type",
        "cn_by_source": "SELECT source,count(DISTINCT avibase_id) FROM distributions GROUP BY source",
        "aliases_by_source": "SELECT source,count(*) FROM taxon_names WHERE language='zh' AND NOT is_primary GROUP BY source",
        "terms": "SELECT kind,count(*) FROM search_terms GROUP BY kind",
    }.items():
        stats[key] = dict(db.execute(sql))
    stats["cn_species"] = db.execute("SELECT count(in_china) FROM species").fetchone()[0]
    stats["review_rows"] = dict(Counter(row[0] for row in reviews))
    stats["missing_zh"] = stats["ranks"]["species"] - stats["zh_by_rank"]["species"]
    stats["release"] = db.execute("SELECT value FROM metadata WHERE key='release'").fetchone()[0]
    (out / "quality.json").write_text(
        json.dumps(stats, ensure_ascii=False, sort_keys=True, indent=2) + "\n", encoding="utf-8"
    )
    with (out / "review.tsv").open("w", encoding="utf-8", newline="") as f:
        writer = csv.writer(f, delimiter="\t", lineterminator="\n")
        writer.writerow(("reason", "avibase_id", "scientific", "zh"))
        writer.writerows(sorted(reviews))
    return stats


def build(output=DATA, inputs=INPUTS, rules_path=RULES):
    manifest = check_sources(inputs)
    rules = json.loads(rules_path.read_bytes())
    metadata = {
        "release": manifest["avilist.tsv"]["version"],
        "sources": json.dumps(manifest, ensure_ascii=False, sort_keys=True),
        "rules_sha256": sha256(rules_path),
        "pypinyin": pypinyin.__version__,
    }
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        staging = Path(tmp)
        db = sqlite3.connect(staging / "taxonomy.db")
        try:
            db.execute("PRAGMA foreign_keys=ON")
            db.executescript(Path(__file__).with_name("schema.sql").read_text(encoding="utf-8"))
            reviews = []
            with db:
                db.executemany("INSERT INTO metadata VALUES (?,?)", metadata.items())
                load_taxa(db, inputs, rules, reviews)
            validate(db)
            stats = report(db, reviews, staging)
        finally:
            db.close()
        for name in ("taxonomy.db", "review.tsv", "quality.json"):
            os.replace(staging / name, output / name)
    return stats
