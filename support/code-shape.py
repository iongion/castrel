#!/usr/bin/env python3
"""No source file over 700 lines (make code-shape): comments of every kind and imports are not counted; blank lines
and tests are. Lists the Rust files over the limit, largest first, and exits 1 when there is one."""

import pathlib
import sys

LIMIT = 700
ROOTS = ["crates"]


def code_lines(path: pathlib.Path) -> int:
    count, in_block, in_use = 0, False, False
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if in_block:
            in_block = "*/" not in line
            continue
        if line.startswith("/*"):
            in_block = "*/" not in line
            continue
        if line.startswith("//"):
            continue
        if in_use:
            in_use = not line.endswith(";")
            continue
        if line.startswith(("use ", "pub use ", "pub(crate) use ", "pub(super) use ")):
            in_use = not line.endswith(";")
            continue
        count += 1
    return count


def main() -> int:
    files = [p for root in ROOTS for p in pathlib.Path(root).rglob("*.rs") if "target" not in p.parts]
    counted = sorted(((code_lines(p), p) for p in files), reverse=True)
    over = [(n, p) for n, p in counted if n > LIMIT]
    for n, p in over:
        print(f"{n:5} {p}")
    if over:
        print(f"{len(over)} file(s) over {LIMIT} code lines: split by responsibility (CLAUDE.md, Code shape)")
        return 1
    print(f"Every Rust file is within {LIMIT} code lines (largest: {counted[0][0]}, {counted[0][1]})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
