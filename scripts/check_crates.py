#!/usr/bin/env python3
"""Checks every crate's manifest against the crate rules: crates/README.md, or
docs/CRATES.md in a project whose crates sit at the repository root.

    scripts/check_crates.py

The rules' table (between `<!-- crates:begin -->` and `<!-- crates:end -->`) says
which workspace crates each crate may depend on, which crates and restricted libraries its
tests may add, and which restricted libraries it may use; the restricted libraries are listed between
`<!-- restricted:begin -->` and `<!-- restricted:end -->`. Its mermaid diagram must show
exactly the table's edges. Exits 1 listing every violation, 0 when all hold.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
README = next(
    (p for p in (ROOT / "crates" / "README.md", ROOT / "docs" / "CRATES.md") if p.exists()),
    ROOT / "crates" / "README.md",
)


def names(text):
    """The `backticked` names in a piece of text."""
    return set(re.findall(r"`([^`]+)`", text))


def section(text, tag):
    """The text between `<!-- TAG:begin -->` and `<!-- TAG:end -->`."""
    block = re.search(rf"<!-- {tag}:begin -->(.*?)<!-- {tag}:end -->", text, re.S)
    if not block:
        sys.exit(f"{README}: no section between the {tag}:begin/end markers")
    return block.group(1)


def rules(text):
    """The rules table, by crate."""
    table = {}
    for line in section(text, "crates").splitlines():
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) != 4 or not cells[0].startswith("`"):
            continue
        crate = cells[0].strip("`")
        if crate in table:
            sys.exit(f"{README}: `{crate}` is in the table twice")
        table[crate] = {
            "deps": names(cells[1]),
            "dev": names(cells[2]),
            "restricted": names(cells[3]),
        }
    return table


def diagram(text):
    """The mermaid diagram's edges, as (from, to) crate names.

    A node is the crate its label names (`cli[my-app: the command line]` is `my-app`);
    a node without a label is its id with `_` as `-`.
    """
    block = re.search(r"```mermaid\n(.*?)```", text, re.S)
    if not block:
        sys.exit(f"{README}: no mermaid diagram")
    body = block.group(1)
    labels = {
        m.group(1): m.group(2).strip()
        for m in re.finditer(r"^\s*(\w+)\[([^\]:]+)[\]:]", body, re.M)
    }

    def crate(node):
        return labels.get(node, node.replace("_", "-"))

    edges = set()
    for line in body.splitlines():
        m = re.fullmatch(r"\s*(\w+)\s*-->\s*(\w+)\s*", line)
        if m:
            edges.add((crate(m.group(1)), crate(m.group(2))))
    return edges


def main():
    if not README.exists():
        sys.exit("no crate rules: neither crates/README.md nor docs/CRATES.md exists")
    text = README.read_text(encoding="utf-8")
    table = rules(text)
    restricted = names(section(text, "restricted"))
    run = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=ROOT, capture_output=True, text=True,
    )
    if run.returncode != 0:
        sys.exit(f"cargo metadata failed:\n{run.stderr.strip()}")
    meta = json.loads(run.stdout)
    workspace = {p["name"] for p in meta["packages"]}
    errors = []

    for crate in sorted(workspace - table.keys()):
        errors.append(f"`{crate}` is in the workspace but not in the table")
    for crate in sorted(table.keys() - workspace):
        errors.append(f"`{crate}` is in the table but not in the workspace")
    for crate, rule in sorted(table.items()):
        for lib in sorted(rule["restricted"] - restricted):
            errors.append(f"`{crate}` lists `{lib}`, which isn't a restricted library")
        for name in sorted(rule["dev"] - table.keys() - restricted):
            errors.append(f"`{crate}`'s tests list `{name}`: neither a crate nor a restricted library")

    table_edges = {(c, d) for c, r in table.items() for d in r["deps"]}
    drawn = diagram(text)
    for a, b in sorted(drawn - table_edges):
        errors.append(f"the diagram has {a} --> {b}, the table doesn't")
    for a, b in sorted(table_edges - drawn):
        errors.append(f"the table has {a} --> {b}, the diagram doesn't")

    for package in sorted(meta["packages"], key=lambda p: p["name"]):
        crate = package["name"]
        rule = table.get(crate)
        if rule is None:
            continue
        for dep in package["dependencies"]:
            name, dev = dep["name"], dep["kind"] == "dev"
            if name in workspace:
                allowed = rule["deps"] | (rule["dev"] if dev else set())
                if name not in allowed:
                    kind = "a dev-dependency" if dev else "a dependency"
                    errors.append(f"`{crate}` has {kind} on `{name}`, not allowed")
            elif name in restricted:
                allowed = rule["restricted"] | (rule["dev"] if dev else set())
                if name not in allowed:
                    errors.append(f"`{crate}` depends on `{name}`, restricted to other crates")

    where = README.relative_to(ROOT)
    if errors:
        print(f"{len(errors)} violation(s) of {where}:")
        for e in errors:
            print(f"  {e}")
        return 1
    print(f"{len(workspace)} crates follow {where}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
