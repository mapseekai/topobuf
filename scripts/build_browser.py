#!/usr/bin/env python3
"""Compatibility entrypoint delegating to the canonical browser build."""
from pathlib import Path
import subprocess
ROOT = Path(__file__).resolve().parents[1]
if __name__ == "__main__":
    subprocess.run(["pnpm", "build:browser"], cwd=ROOT, check=True)
