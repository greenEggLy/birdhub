"""Offline catalogue for BirdHub. Querying it only requires Python and SQLite."""

from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "data"
INPUTS = DATA / "sources"
CATALOGUE = DATA / "taxonomy.db"
