#!/usr/bin/env python3
"""Regenerate or check the dependency inventory embedded in kq."""

import argparse
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
INVENTORY = ROOT / "crates/kq-cli/DEPENDENCY-LICENSES.txt"
TARGETS = [
    f"{arch}-{platform}"
    for arch in ("aarch64", "x86_64")
    for platform in ("apple-darwin", "pc-windows-msvc", "unknown-linux-gnu")
]


def render_inventory():
    packages = {}
    for target in TARGETS:
        graph = subprocess.check_output(
            [
                "cargo", "tree", "--color", "never", "--locked", "-p", "kq-cli", "--target", target,
                "--edges", "normal", "--prefix", "none", "--format", "{p}|{l}",
            ],
            cwd=ROOT,
            text=True,
        )
        for line in graph.splitlines():
            package, license_expression = line.removesuffix(" (*)").split("|", 1)
            if " (" + str(ROOT) + "/" in package:
                package = package.split(" (", 1)[0]
            if not license_expression:
                raise SystemExit(f"Missing Cargo license expression for {package} ({target})")
            packages.setdefault((package, license_expression), set()).add(target)
    return "Package | Cargo license expression | Cargo targets\n" + "".join(
        f"{package} | {license_expression} | {', '.join(sorted(targets))}\n"
        for (package, license_expression), targets in sorted(packages.items())
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    data = render_inventory()
    if parser.parse_args().check:
        if INVENTORY.read_text(encoding="utf-8") != data:
            parser.exit(1, "Re-run python3 scripts/kq-dependency-inventory.py\n")
    else:
        INVENTORY.write_text(data, encoding="utf-8", newline="\n")
