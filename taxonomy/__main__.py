"""Build the BirdHub SQLite catalogue or inspect it without the desktop app."""

import argparse
import json
import sqlite3
from contextlib import closing
from pathlib import Path

from . import CATALOGUE, DATA
from .search import children, connect, search


def main():
    cli = argparse.ArgumentParser(prog="python -m taxonomy", description=__doc__)
    sub = cli.add_subparsers(dest="action", required=True)
    build = sub.add_parser("build", help="从离线输入生成名录和校验报告")
    build.add_argument("--output", type=Path, default=DATA, help="输出目录")
    query = sub.add_parser("search", help="搜索鸟种")
    query.add_argument("text")
    query.add_argument("--limit", type=int, default=15)
    query.add_argument(
        "--recent", nargs="+", metavar="ID", default=[], help="最近标注的物种 ID，最近的在前"
    )
    tree = sub.add_parser("tree", help="查看下一级分类及所属物种数")
    tree.add_argument("parent", nargs="?", help="上级的学名或中文名。省略时列出各目")
    for cmd in (tree, query):
        cmd.add_argument("--db", type=Path, default=CATALOGUE)
        cmd.add_argument("--china", action="store_true", help="仅限有中国名录记录的鸟种")
        cmd.add_argument(
            "--collected", nargs="*", metavar="ID", help="限定到指定的 Avibase ID 集合"
        )
        cmd.add_argument("--json", action="store_true")
    args = cli.parse_args()
    if args.action == "build":
        from .build import build as compile_catalogue

        stats = compile_catalogue(args.output)
        print(args.output / "taxonomy.db")
        print(json.dumps(stats, ensure_ascii=False, indent=2))
        return

    if not args.db.is_file():
        cli.error(f"缺少 {args.db}，请先运行 uv run python -m taxonomy build")
    filters = {"collected": args.collected, "china_only": args.china}
    try:
        with closing(connect(args.db)) as db:
            if args.action == "tree":
                parent = None
                if args.parent:
                    matches = db.execute(
                        """SELECT seq FROM taxa WHERE rank!='species'
                           AND (scientific=? COLLATE NOCASE OR zh=?)""",
                        (args.parent, args.parent),
                    ).fetchall()
                    if len(matches) != 1:
                        cli.error("请提供唯一的目、科、属名，可使用学名")
                    parent = matches[0]["seq"]
                results = children(db, parent, **filters)
            else:
                if args.limit < 1:
                    cli.error("--limit 必须大于 0")
                results = search(db, args.text, limit=args.limit, recent=args.recent, **filters)
    except sqlite3.Error as exc:
        cli.error(str(exc))

    if args.json:
        print(json.dumps([dict(row) for row in results], ensure_ascii=False, indent=2))
    elif not results:
        print("没有匹配的鸟种或分类")
    else:
        for row in results:
            if args.action == "tree":
                print(
                    row["zh"] or row["english"] or "—",
                    row["scientific"],
                    f"{row['species_count']} 种",
                    sep="\t",
                )
            else:
                print(
                    row["zh"] or "—",
                    row["english"],
                    row["scientific"],
                    "CN" if row["in_china"] else "—",
                    row["avibase_id"],
                    sep="\t",
                )


if __name__ == "__main__":
    main()
