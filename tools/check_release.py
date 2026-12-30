"""Check a clean release checkout and inspect the files in the resulting bundle."""

import argparse
import hashlib
import json
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

NOTICE = "image-processing-licenses.txt"
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

AVILIST_NOTICE = "AviList-NOTICE.txt"
RESOURCES = {
    f"../docs/{NOTICE}": NOTICE,
    "../catalogue/NOTICE.txt": AVILIST_NOTICE,
    "../.cache/public/taxonomy.db": "taxonomy.db",
}
ALLOWED = re.compile(
    r"(?:\.gitattributes|\.gitignore|\.github/workflows/release\.yml|README\.md|"
    r"index\.html|package(?:-lock)?\.json|tsconfig\.json|vite\.config\.ts|pyproject\.toml|uv\.lock|"
    r"catalogue/(?:avilist\.tsv|NOTICE\.txt)|data/\.gitkeep|docs/image-processing-licenses\.txt|"
    r"(?:crates/preview|src-tauri)/(?:Cargo\.(?:toml|lock)|build\.rs|src/\w+\.rs)|"
    r"crates/preview/(?:native/bridge\.cpp|tests/preview\.rs)|"
    r"src-tauri/(?:src/schema\.sql|tauri\.conf\.json|capabilities/main\.json)|"
    r"src-tauri/icons/(?:icon\.(?:icns|ico|png)|(?:StoreLogo|Square\d+x\d+Logo|"
    r"32x32|64x64|128x128(?:@2x)?)\.png)|"
    r"src/(?:\w+\.(?:tsx?|css)|(?:mark|landscape)\.svg)|"
    r"taxonomy/(?:\w+\.py|schema\.sql)|tests/\w+\.test\.mjs|"
    r"tools/(?:fetch_libraw|check_release)\.py)"
)


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def check_source(tag):
    from taxonomy.public import SHA256, SOURCE

    require(hashlib.sha256(SOURCE.read_bytes()).hexdigest() == SHA256, "AviList digest mismatch")
    paths = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT).decode().split("\0")[:-1]
    require("data/.gitkeep" in paths, "Missing tracked data/.gitkeep")
    for name in paths:
        path = ROOT / name
        require(ALLOWED.fullmatch(name), f"Unexpected tracked path: {name}")
        require(not path.is_symlink() and path.is_file(), f"Invalid file: {name}")
        content = path.read_bytes()
        require(not content.startswith(b"SQLite format 3\0"), f"Database in source: {name}")
        if not name.startswith("src-tauri/icons/"):
            require(b"\x00" not in content, f"Unexpected binary: {name}")
            content.decode("utf-8")
    keep = ROOT / "data/.gitkeep"
    require(list(keep.parent.iterdir()) == [keep] and not keep.read_bytes(), "Data must be empty")
    config = json.loads((ROOT / "src-tauri/tauri.conf.json").read_bytes())
    require(config["bundle"]["resources"] == RESOURCES, "Unexpected resources")
    package = json.loads((ROOT / "package.json").read_bytes())
    cargo = tomllib.loads((ROOT / "src-tauri/Cargo.toml").read_text(encoding="utf-8"))
    require(
        re.fullmatch(r"v\d+\.\d+\.\d+", tag)
        and tag[1:] == config["version"] == package["version"] == cargo["package"]["version"],
        "Tag and app versions must match",
    )
    print(f"Checked {len(paths)} tracked files for {tag}")


def check_bundle(folder, mac):
    from taxonomy.public import build

    # Regenerate in a new directory, never trusting the cache used by the packager.
    with tempfile.TemporaryDirectory() as tmp:
        clean = Path(tmp) / "taxonomy.db"
        build(clean)
        expected = {
            "taxonomy.db": clean.read_bytes(),
            AVILIST_NOTICE.lower(): (ROOT / "catalogue/NOTICE.txt").read_bytes(),
            NOTICE: (ROOT / "docs" / NOTICE).read_bytes(),
        }
    files = []
    prefix = "contents/resources/" if mac else ""
    for path in folder.rglob("*"):
        require(not path.is_symlink(), "Unexpected symlink")
        if not path.is_file():
            continue
        name = path.relative_to(folder).as_posix().lower()
        if name in {prefix + key for key in expected}:
            require(path.read_bytes() == expected[path.name.lower()], f"Resource mismatch: {name}")
            files.append(name)
            continue
        if mac:
            allowed = name in {
                "contents/info.plist",
                "contents/macos/birdhub",
                "contents/resources/icon.icns",
                "contents/_codesignature/coderesources",
            }
        else:
            allowed = name in {"birdhub.exe", "uninstall.exe"} or (
                name.startswith("$pluginsdir/")
                and path.suffix.lower() in {".dll", ".exe", ".ico", ".bmp"}
            )
        require(allowed, f"Unexpected bundle file: {name}")
        files.append(name)
    for key in expected:
        require(files.count(prefix + key) == 1, f"Missing or duplicate resource: {key}")
    require(("contents/macos/birdhub" if mac else "birdhub.exe") in files, "Missing executable")
    print("Verified package contents", sorted(files))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tag")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--app", type=Path)
    group.add_argument("--nsis", type=Path)
    args = parser.parse_args()
    check_source(args.tag)
    if args.app:
        check_bundle(args.app, True)
    if args.nsis:
        with tempfile.TemporaryDirectory() as tmp:
            subprocess.run(["7z", "x", "-y", f"-o{tmp}", str(args.nsis)], check=True)
            check_bundle(Path(tmp), False)
