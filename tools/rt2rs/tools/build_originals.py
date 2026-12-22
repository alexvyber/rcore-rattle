#!/usr/bin/env python3
"""Compile the original example programs from the same Bazel graph as rt2rs."""

import argparse
import ast
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import subprocess
import time

LIBS = "core os access heap global alloc std".split()


def declaration(src, root, name):
    build = src / Path(root).parent.parent / "BUILD.bazel"
    for statement in ast.parse(build.read_text()).body:
        call = getattr(statement, "value", None)
        if not isinstance(call, ast.Call):
            continue
        attrs = {
            k.arg: ast.literal_eval(k.value) for k in call.keywords if k.arg in ("name", "deps")
        }
        if attrs.get("name") == name:
            return attrs.get("deps", [])
    raise ValueError(build)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument(
        "source", type=Path, help="Rattle source root containing library/ and examples/"
    )
    cli.add_argument("index", type=Path, help="rt2rs workspace targets.json")
    cli.add_argument("compiler", type=Path)
    cli.add_argument("output", type=Path, help="new working directory outside the source tree")
    cli.add_argument("--runner", type=Path)
    cli.add_argument("--threads", type=int, default=2)
    cli.add_argument("--jobs", type=int, default=1)
    cli.add_argument("--only", nargs="+")
    args = cli.parse_args()
    src = args.source.resolve()
    out = args.output.resolve()
    if out == src or src in out.parents:
        raise ValueError("use a separate build directory")
    crates = json.loads(args.index.read_text())
    cmd = ([str(args.runner.resolve())] if args.runner else []) + [str(args.compiler.resolve())]
    common = ["--threads", str(args.threads), "--library-crates", ",".join(LIBS)]
    out.mkdir(parents=True)
    libs = out / "lib"
    libs.mkdir()
    bins = out / "bin"
    bins.mkdir()

    def run(step, name, path, options):
        start = time.monotonic()
        proc = subprocess.run(
            [*cmd, step, "--crate-name", name, "--output", str(path), *common, *options],
            cwd=src,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        notes = [s for s in proc.stdout.splitlines() if "no theorem covers" not in s]
        print(
            f"{step} {path.name} {time.monotonic() - start:.2f}s " + "\n".join(notes[-15:]),
            flush=True,
        )
        proc.check_returncode()
        if not path.stat().st_size:
            raise RuntimeError(path)

    for name in LIBS:
        root = f"library/{name}/src/lib.rt"
        deps = ([] if name == "core" else ["core"]) + [
            d.split("/")[-1] for d in declaration(src, root, name)
        ]
        refs = []
        for dep in deps:
            refs.extend(
                [
                    "--interface",
                    str(libs / (dep + ".rti")),
                    "--codegen-interface",
                    str(libs / (dep + ".rtc")),
                ]
            )
        run(
            "interface",
            name,
            libs / (name + ".rti"),
            ["--codegen-output", str(libs / (name + ".rtc")), *refs, root],
        )
        run("bodies", name, libs / (name + ".rtb"), [*refs, root])

    def build(label):
        ordered = {}

        def visit(key):
            data = crates[key]
            name = key.split(":")[-1].split("/")[-1]
            if name in ordered:
                assert ordered[name].startswith(name + "=" + data["root"] + ",")
                return name
            deps = ["core"]
            if "//library/std" in declaration(src, data["root"], name):
                deps.append("std")
            deps.extend(visit(dep) for dep in data["deps"])
            ordered[name] = name + "=" + data["root"] + "," + ",".join(deps)
            return name

        name = visit(label)
        path = bins / crates[label]["name"]
        run(
            "build",
            name,
            path,
            [
                "--unproved",
                "-O3",
                "--whole-program",
                *[f"{lib}={libs}/{lib}.rti" for lib in LIBS],
                *ordered.values(),
            ],
        )
        path.chmod(0o755)

    targets = [
        k
        for k, d in crates.items()
        if d["kind"] == "bin" and (not args.only or d["name"] in args.only)
    ]
    if args.only and len(targets) != len(set(args.only)):
        raise ValueError("unknown executable")
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        list(pool.map(build, sorted(targets)))


if __name__ == "__main__":
    main()
