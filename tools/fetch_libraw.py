"""Fetch the tested LibRaw snapshot into the project's private build cache."""

import hashlib
import io
import tarfile
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.request import urlopen

REV = "b2065d21f2fa40c732d7b2eccb04ddf097366659"
SHA256 = "1f376f073a3cd77be96c417c1cdf7825d96c58ef259a9682c2eae415298e693e"
URL = f"https://codeload.github.com/LibRaw/LibRaw/tar.gz/{REV}"
ROOT = Path(__file__).resolve().parents[1] / ".cache"
DEST = ROOT / f"LibRaw-{REV}"


def fetch(archive=None):
    if (DEST / "libraw/libraw.h").exists():
        return DEST
    ROOT.mkdir(parents=True, exist_ok=True)
    if archive:
        content = Path(archive).read_bytes()
    else:
        with urlopen(URL, timeout=60) as response:
            content = response.read()
    if hashlib.sha256(content).hexdigest() != SHA256:
        raise ValueError("Unexpected LibRaw archive SHA-256")
    with TemporaryDirectory(dir=ROOT) as tmp, tarfile.open(fileobj=io.BytesIO(content)) as tar:
        tar.extractall(tmp, filter="data")
        (Path(tmp) / DEST.name).rename(DEST)
    return DEST


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--archive", type=Path, help="Use a local copy of the pinned source archive"
    )
    print(fetch(parser.parse_args().archive))
