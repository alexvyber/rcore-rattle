#!/usr/bin/env python3
"""Exercise the public CLI with an unrelated two-package project."""

import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile

PROJECT = Path(__file__).resolve().parents[1]
TOOL = PROJECT / "target/release/rt2rs"
PROFILE = """
[imports]
"vendor::add" = "math::sum"

[optimization]
relax_inline_always = ["demo::make"]
methods = ["answer"]

[workspace]
layout = "crate"
rules = { executable = "bin", component = "lib" }
roots = ["//demo:demo"]
verify_translation = true

[workspace.choices]
backend = ["missing", "math"]

[workspace.aliases]
"demo:backend" = "deps/{backend}"
"""


def check(root):
    source, output = root / "input", root / "output"
    config = root / "profile.toml"
    config.write_text(PROFILE)
    app = source / "demo"
    lib = source / "deps/math"
    for folder in (app, lib):
        (folder / "src").mkdir(parents=True)
    (app / "BUILD.bazel").write_text('executable(name = "demo", deps = [":backend"])')
    (lib / "BUILD.bazel").write_text('component(name = "math")')
    (lib / "src/lib.rt").write_text("pub fn sum(x:u8, y:u8) -> u8 { x + y }")
    entry = app / "src/main.rt"
    entry.write_text("""
macro_rules! make {
    () => {
        #[inline(always)] fn answer() -> u8 { vendor::add(20, 22) }
    }
}
make!();
fn main() -> u8 ensures { ok } { answer() }
""")
    command = [sys.executable, "-B", PROJECT / "workspace.py", source, output, "--config",
               config, "--select", "backend=math", "--relax-inlining"]
    subprocess.run(command, check=True)
    rust = output / "demo/src/main.rs"
    if "#[inline] fn answer()" not in rust.read_text():
        raise RuntimeError("root module optimization was skipped")
    flags = ["--config", config, "--module", "demo", "--relax-inlining"]
    verify = [TOOL, "verify-translation", entry, rust]
    subprocess.run([*verify, *flags], check=True)

    def rejected(args, expected):
        p = subprocess.run(args, capture_output=True, text=True)
        if p.returncode == 0 or expected not in p.stderr:
            raise RuntimeError(f"expected rejection containing {expected!r}, got {p.stderr}")

    rejected(verify, "differs from fresh translation")
    rejected([TOOL, "translate", entry, rust, *flags], "File exists")
    rejected([*command, "--select", "backend=unknown"], "choose backend")
    rejected([*command, "--group", "unknown"], "unknown workspace group")
    env = dict(os.environ, CARGO_TARGET_DIR=str(output / "target"))
    subprocess.run(["cargo", "build", "--offline", "--quiet"], cwd=output, env=env, check=True)
    result = subprocess.run([output / "target/debug/demo"])
    if result.returncode != 42:
        raise RuntimeError(f"expected status 42, got {result.returncode}")
    print("Custom profile compiled, linked and returned 42")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scratch", type=Path)
    with tempfile.TemporaryDirectory(dir=parser.parse_args().scratch.resolve()) as tmp:
        check(Path(tmp))
