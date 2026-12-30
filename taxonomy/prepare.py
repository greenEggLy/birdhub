"""Project downloaded checklists into small, auditable TSV inputs for offline builds."""

import argparse
import csv
import hashlib
import json
from pathlib import Path

from python_calamine import CalamineWorkbook

from . import INPUTS


def rows(path, sheet):
    book = CalamineWorkbook.from_path(str(path))
    return book.get_sheet_by_name(sheet, load_merged_cells=False).iter_rows()


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def prepare(raw: Path, ebird: Path, out: Path):
    out.mkdir(parents=True, exist_ok=True)
    manifests = {}

    def save(filename, header, records, source, url, version):
        target = out / filename
        with target.open("w", encoding="utf-8", newline="") as stream:
            writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
            writer.writerow(header.split())
            writer.writerows(records)
        manifests[filename] = {
            "url": url,
            "version": version,
            "input_sha256": digest(source),
            "sha256": digest(target),
        }

    path = raw / "avi.json"
    avilist = json.loads(path.read_bytes())
    # The public Explorer lists columns in versions.json, including empty cells.
    columns = list(json.loads((raw / "versions.json").read_bytes())["columnMap"])
    selected = [
        "sequence",
        "rank",
        "order",
        "family",
        "name",
        "extinct",
        "cornellCode",
        "avibaseId",
        "sciName",
    ]
    positions = [columns.index(field) for field in selected]
    rank_position = columns.index("rank")
    if any(len(row) != len(columns) for row in avilist):
        raise ValueError("Unexpected AviList Explorer row width")
    save(
        "avilist.tsv",
        "seq rank order family english extinction code avibase_id scientific",
        ([row[i] for i in positions] for row in avilist if row[rank_position] != "subspecies"),
        path,
        "https://explore.avilist.org/data/avilist-2026.json",
        "AviList v2026",
    )

    path = raw / "ioc.xlsx"
    sheet = rows(path, "List")
    header = next(sheet)
    sci, zh = header.index("IOC_15.2"), header.index("Chinese")
    save(
        "ioc.tsv",
        "scientific zh",
        ((r[sci].strip(), r[zh].strip()) for r in sheet if r[zh]),
        path,
        "https://www.worldbirdnames.org/new/ioc-lists/master-list-2/",
        "IOC 15.2",
    )

    rows_zh = sorted(
        (r["speciesCode"], r["sciName"].strip(), r["comName"].strip())
        for r in json.loads(ebird.read_bytes())
        if r["category"] == "species"
    )
    save(
        "ebird.tsv",
        "code scientific zh",
        rows_zh,
        ebird,
        "https://api.ebird.org/v2/ref/taxonomy/ebird?fmt=json&locale=zh_SIM",
        "eBird zh_SIM · local snapshot, upstream year unspecified",
    )

    # China checklist is in Clements taxonomy. Store only the corresponding species codes.
    cn = set((raw / "cn.txt").read_text(encoding="utf-8").splitlines())
    cn.discard("Molothrus ater")  # marked 'Uncertain origin' in the 2026-11-11 list
    codes = [code for code, scientific, _ in rows_zh if scientific in cn]
    if len(cn) != 1467 or len(codes) != len(cn):
        raise ValueError("Review changes in the China checklist before updating")
    save(
        "avibase-cn.tsv",
        "code",
        ((code,) for code in codes),
        raw / "cn.txt",
        "https://avibase.bsc-eoc.org/checklist.jsp?region=cn",
        "Avibase CN · Clements 2026 · 2026-11-11",
    )

    path = raw / "cbr.xls"
    checklist = []
    for number, scientific, zh, english, *_ in rows(path, "Checklist_10.0"):
        if isinstance(number, (int, float)):
            if scientific.isupper():
                checklist.append(("family", english.split()[0], zh.strip()))
            else:
                checklist.append(("species", scientific.strip(), zh.strip()))
    save(
        "cbr.tsv",
        "rank scientific zh",
        checklist,
        path,
        "https://www.xcc.edu.cn/qhsd/kpxc/swml/683961/index.html",
        "CBR 10.0 · 2022 · main checklist",
    )

    path = raw / "zh4.json"
    regional = [r for r in json.loads(path.read_bytes()) if r["version"].startswith("Z4-")]
    versions = {r["version"] for r in regional}
    if len(versions) != 1:
        raise ValueError("Expected one China Bird Report regional list version")
    save(
        "birdreport.tsv",
        "scientific english zh",
        sorted(
            (r["latinname"].strip(), r["englishname"].strip(), r["name"].strip()) for r in regional
        ),
        path,
        "https://www.birdreport.cn/assets/json/birdlist.json",
        versions.pop(),
    )

    (out / "manifest.json").write_text(
        json.dumps(manifests, ensure_ascii=False, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--raw", type=Path, default=Path(".cache/sources"))
    parser.add_argument("--ebird", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=INPUTS)
    args = parser.parse_args()
    prepare(args.raw, args.ebird, args.output)
