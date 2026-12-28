"""Run bounded native checks in temporary roots with a pinned SlopGate build."""

import argparse
from pathlib import Path
import importlib
import sys
from core import bench, execute

AREAS = [
    "languages",
    "grammars",
    "database",
    "terminals",
    "web",
    "patterns",
    "protocol",
    "contracts",
    "formats",
    "documents",
    "interfaces",
]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--area", action="append", choices=AREAS)
    p.add_argument("--case", action="append")
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--workers", type=int, default=3, choices=range(1, 9))
    p.add_argument("--binary", type=Path, default=bench.BINARY)
    args = p.parse_args()
    bench.BINARY = args.binary.resolve(strict=True)
    jobs = [
        j
        for area in args.area or AREAS
        for j in importlib.import_module(area).jobs()
        if not args.case or j[1] in args.case
    ]
    missing = set(args.case or []) - {j[1] for j in jobs}
    if missing:
        p.error("unknown or unselected case " + ", ".join(sorted(missing)))
    if len({(j[0], j[1]) for j in jobs}) != len(jobs):
        p.error("duplicate jobs")
    if not jobs:
        p.error("no cases selected")
    return execute(jobs, args.out, args.workers)


if __name__ == "__main__":
    sys.exit(main())
