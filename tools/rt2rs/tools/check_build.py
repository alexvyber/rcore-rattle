#!/usr/bin/env python3
"""Build the generated workspace and verify one compiled artifact per declared target."""
import argparse
from collections import Counter
import csv
import json
import os
from pathlib import Path
import subprocess
import sys


def build(root, target, release):
    index = json.loads((root / "targets.json").read_text())
    kinds = Counter(row["kind"] for label, row in index.items() if label.startswith("examples/"))
    # The extended checkout adds four D-Bus executables to the upstream suite.
    dbus = any(label.startswith("examples/dbus") for label in index)
    if kinds != {"lib": 31, "bin": 17 if dbus else 13}:
        raise ValueError(f"unexpected example inventory: {kinds}")
    cmd = ["cargo", "build", "--offline", "--workspace", "--keep-going",
           "--target-dir", str(root / "target"), "--message-format=json"]
    env = dict(os.environ)
    if release:
        cmd.append("--release")
    if target:
        cmd.extend(["--target", target])
        if target == "x86_64-unknown-linux-gnu" and sys.platform == "darwin":
            env.setdefault("CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER",
                           str(Path(__file__).resolve().with_name("linux-cc")))
    result = subprocess.run(cmd, cwd=root, env=env, stdout=subprocess.PIPE, text=True)
    outputs = {}
    warnings = 0
    for line in result.stdout.splitlines():
        msg = json.loads(line)
        if msg["reason"] == "compiler-message":
            if msg["message"]["level"] == "error":
                print(msg["message"]["rendered"], file=sys.stderr)
            elif msg["message"]["level"] == "warning":
                warnings += 1
        if msg["reason"] != "compiler-artifact":
            continue
        ident = msg["target"]
        key = (ident["name"], ident["kind"][0])
        if key in outputs:
            raise ValueError(f"duplicate target: {key}")
        if key[1] == "lib":
            outputs[key] = Path(next(path for path in msg["filenames"] if path.endswith(".rlib")))
        elif key[1] == "bin":
            outputs[key] = Path(msg["executable"])
    result.check_returncode()
    rows = []
    for label, row in sorted(index.items()):
        path = outputs[row["name"], row["kind"]]
        with path.open("rb") as f:
            header = f.read(20)
        if row["kind"] == "lib":
            ok = header.startswith(b"!<arch>\n")
        elif target == "x86_64-unknown-linux-gnu":
            ok = header.startswith(b"\x7fELF\x02\x01") and header[18:20] == b">\x00"
        elif not target and sys.platform == "darwin":
            ok = header.startswith(b"\xcf\xfa\xed\xfe")
        else:
            ok = len(header) == 20 and os.access(path, os.X_OK)
        if not ok:
            raise ValueError(f"incorrect output format for {path}")
        rows.append([label, row["kind"], row["root"], row["name"], "pass", path.stat().st_size])
    profile = "release" if release else "debug"
    report = root / f"{target or 'native'}-{profile}.csv"
    with report.open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["label", "kind", "source", "artifact", "status", "bytes"])
        writer.writerows(rows)
    count = sum(kinds.values())
    print(f"{report}: {count}/{count} examples, {len(rows)} total targets, {warnings} warnings")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("workspace", type=Path)
    parser.add_argument("--target")
    parser.add_argument("--release", action="store_true")
    args = parser.parse_args()
    build(args.workspace.resolve(), args.target, args.release)
