#!/usr/bin/env python3
"""Generate a Cargo workspace using declarative translation and Bazel settings."""
import argparse
import ast
from concurrent.futures import ThreadPoolExecutor
from collections import Counter
import json
from pathlib import Path
import re
import subprocess

PROJECT = Path(__file__).resolve().parent
QUOTE = json.dumps


def load_profile(config):
    try:
        import tomllib
    except ImportError:
        # macOS system Python can be 3.9 even with a newer Python installed.
        try:
            import tomli as tomllib
        except ImportError:
            python = Path("/opt/homebrew/bin/python3")
            if not python.is_file():
                raise ValueError("Use Python 3.11+ or install tomli") from None
            return json.loads(subprocess.check_output([
                python, "-IB", "-c",
                "import json,sys,tomllib; print(json.dumps(tomllib.loads(sys.stdin.read())))",
            ], input=config.read_text(), text=True))
    return tomllib.loads(config.read_text())


def relative(path):
    path = Path(path)
    if path.is_absolute() or ".." in path.parts:
        raise ValueError(f"unsafe workspace path {path}")
    return path


def package(name):
    if not re.fullmatch(r"[a-zA-Z_][a-zA-Z0-9_-]*", name):
        raise ValueError(f"invalid package name {name!r}")
    return name


def canonical(label, directory=None):
    """Resolve local labels and normalize //path/to/pkg:pkg to path/to/pkg."""
    if directory and label.startswith(":"):
        label = directory + label
    label = label.removeprefix("//")
    folder, sep, name = label.partition(":")
    return folder if sep and Path(folder).name == name else label


def read_targets(src, directory, settings):
    """Read literal Bazel target attributes without evaluating Starlark."""
    build = src / relative(directory) / "BUILD.bazel"
    for stmt in ast.parse(build.read_text(), filename=str(build)).body:
        call = getattr(stmt, "value", None)
        if not isinstance(stmt, ast.Expr) or not isinstance(call, ast.Call):
            continue
        kind = settings["rules"].get(getattr(call.func, "id", None))
        if not kind:
            continue
        if kind not in ("lib", "bin"):
            raise ValueError(f"unsupported target kind {kind!r}")
        crate = settings["layout"] == "crate"
        fields = {"name", "deps"} if crate else {"name", "deps", "root", "srcs"}
        attrs = {kw.arg: ast.literal_eval(kw.value) for kw in call.keywords if kw.arg in fields}
        name = package(attrs["name"])
        key = canonical(":" + name, directory)
        folder = Path(directory)
        if crate and not (src / folder / "src").exists() and settings.get("generated_root"):
            folder = relative(settings["generated_root"]) / folder
        root = folder / relative(attrs.get("root", "src/lib.rt" if kind == "lib" else "src/main.rt"))
        if "srcs" in attrs:
            sources = [folder / relative(s) for s in attrs["srcs"]]
        else:
            sources = sorted(f.relative_to(src) for f in (src / folder / "src").rglob("*")
                             if f.is_file() and f.suffix in (".rt", ".rs"))
        deps = [canonical(dep, directory) for dep in attrs.get("deps", [])]
        yield key, dict(name=name, kind=kind, root=root, sources=sources,
                        deps=[d for d in deps if d not in settings.get("ignore", [])])


def options(profile, groups, choices):
    w = profile["workspace"].copy()
    allowed = {"layout", "rules", "roots", "scan", "groups", "ignore", "dependency_prefixes",
               "generated_root", "verify_translation", "aliases", "choices", "extra", "release",
               "dev", "lock"}
    if unknown := w.keys() - allowed:
        raise ValueError(f"unknown workspace settings: {sorted(unknown)}")
    if w.get("layout") not in ("shared", "crate"):
        raise ValueError("workspace.layout must be shared or crate")
    if not w.get("rules"):
        raise ValueError("workspace.rules must map Bazel rules to lib or bin")
    for group in groups:
        if group not in w.get("groups", {}):
            raise ValueError(f"unknown workspace group {group!r}")
        for key, value in w["groups"][group].items():
            if key in ("roots", "scan"):
                w[key] = w.get(key, []) + value
            elif key in ("release", "dev"):
                w[key] = {**w.get(key, {}), **value}
            elif key == "lock":
                w[key] = value
            else:
                raise ValueError(f"unknown group setting {key!r}")
    values = {}
    if choices.keys() - w.get("choices", {}).keys():
        raise ValueError(f"unknown variant in {choices}")
    for name, variants in w.get("choices", {}).items():
        if not isinstance(variants, list) or not variants:
            raise ValueError(f"workspace.choices.{name} must list at least one choice")
        value = choices.get(name, variants[0])
        if value not in variants:
            raise ValueError(f"choose {name} from {variants}")
        values[name] = value
    w["aliases"] = {canonical(k): canonical(v.format_map(values))
                    for k, v in w.get("aliases", {}).items()}
    w["extra"] = [c for c in w.get("extra", []) if not c.get("group") or c["group"] in groups]
    for extra in w["extra"]:
        if unknown := extra.keys() - {"name", "users", "source", "files", "group", "dependencies"}:
            raise ValueError(f"unknown extra package settings: {sorted(unknown)}")
        if ("source" in extra) == ("files" in extra):
            raise ValueError("each extra package requires one of source or files")
    return w


def graph(src, settings):
    targets, available = {}, {}
    prefixes = tuple(settings.get("dependency_prefixes", []))
    roots = [canonical(label) for label in settings.get("roots", [])]
    for folder in settings.get("scan", []):
        for file in sorted((src / relative(folder)).rglob("BUILD.bazel")):
            directory = str(file.parent.relative_to(src))
            for label, item in read_targets(src, directory, settings):
                available[label] = item
                roots.append(label)

    def visit(label):
        if label in targets:
            return
        if label not in available:
            available.update(read_targets(src, label.split(":")[0], settings))
        if label not in available:
            raise ValueError(f"missing target {label}")
        item = targets[label] = available[label]
        if item["root"] not in item["sources"]:
            raise ValueError(f"missing root for {label}: {item['root']}. Check generated inputs.")
        item["deps"] = [settings["aliases"].get(d, d) for d in item["deps"]
                        if not prefixes or d.startswith(prefixes)]
        for dep in item["deps"]:
            visit(dep)

    for label in roots:
        visit(label)
    if not targets:
        raise ValueError("no configured targets")
    for folder in settings.get("scan", []):
        absent = {f.relative_to(src) for f in (src / folder).rglob("*.rt")} - {
            f for c in targets.values() for f in c["sources"]}
        if absent:
            raise ValueError(f"unaccounted sources: {absent}")
    return targets


def manifest(name):
    return ["[package]", f"name = {QUOTE(name)}", 'version = "0.1.0"', 'edition = "2024"',
            "publish = false", "autobins = false"]


def generate(src, out, config, tool, groups=(), choices=None, relax=False):
    if not tool.is_file():
        raise ValueError(f"build the translator first: {tool}")
    if out.is_relative_to(src) or out.is_relative_to(PROJECT):
        raise ValueError("choose a new output directory outside both source trees")
    profile = load_profile(config)
    w = options(profile, groups, choices or {})
    targets = graph(src, w)
    shared = w["layout"] == "shared"
    names = Counter(c["name"] for c in targets.values())
    slugs = {k: package(re.sub(r"[/:-]", "_", k) if shared else c["name"])
             for k, c in targets.items()}
    members = [("packages/" if shared else "") + s for s in slugs.values()]
    members.extend(package(c["name"]) for c in w["extra"])
    if len(set(members)) != len(members):
        raise ValueError("conflicting package directories")
    out.mkdir(parents=True)
    jobs = {}

    def add(source, dest, module):
        if dest in jobs:
            if source != jobs[dest][0]:
                raise ValueError(f"conflicting module {dest}")
            return
        if not source.is_file():
            raise ValueError(f"missing input {source}")
        dest.parent.mkdir(parents=True, exist_ok=True)
        if source.suffix == ".rs":
            if not dest.is_symlink():
                dest.symlink_to(source)
            elif dest.resolve() != source.resolve():
                raise ValueError(f"conflicting source link {dest}")
        elif source.suffix == ".rt":
            jobs[dest] = (source, module)
        else:
            raise ValueError(f"unsupported source {source}")

    index = {}
    for label, c in targets.items():
        slug = slugs[label]
        folder = out / "packages" / slug if shared else out / slug
        folder.mkdir(parents=True)
        name = c["name"] if names[c["name"]] == 1 else slug
        index[label] = dict(name=name, kind=c["kind"], root=c["root"], deps=c["deps"])
        lines = manifest(slug)
        root = c["root"].with_suffix(".rs")
        path = "../../generated/" + str(root) if shared else f"src/{root.name}"
        lines += ["[lib]" if c["kind"] == "lib" else "[[bin]]",
                  f"name = {QUOTE(name)}", f"path = {QUOTE(path)}", "[dependencies]",
                  'rt2rs-compat = { path = ' + QUOTE(str(PROJECT / "compat")) + ' }']
        for dep in c["deps"]:
            alias = targets[dep]["name"]
            lines.append(f'{alias} = {{ package = "{slugs[dep]}", path = "../{slugs[dep]}" }}')
        for extra in w["extra"]:
            if c["name"] in extra["users"]:
                link = package(extra["name"])
                prefix = "../../" if shared else "../"
                lines.append(f'{link} = {{ path = "{prefix}{link}" }}')
        (folder / "Cargo.toml").write_text("\n".join(lines) + "\n")
        for f in c["sources"]:
            relative(f)
            if shared and not (src / f).resolve().is_relative_to(src):
                raise ValueError(f"unexpected source link {f}")
            rel = f.relative_to(c["root"].parent) if not shared else f
            dest = (out / "generated" if shared else folder / "src") / rel.with_suffix(".rs")
            base = c["root"].parent
            subpath = f.relative_to(base) if f.is_relative_to(base) else f
            module = [name, *subpath.with_suffix("").parts]
            if f == c["root"] or module[-1] == "mod":
                module.pop()
            add(src / f, dest, "::".join(module))

    for extra in w["extra"]:
        name = extra["name"]
        if set(extra["users"]) - names.keys():
            raise ValueError(f"missing consumers for {name}")
        folder = out / name
        folder.mkdir()
        if "source" in extra:
            (folder / "src").symlink_to(src / extra["source"])
        else:
            for dest, path in extra["files"].items():
                f = config.parent / path[1:] if path.startswith("@") else src / path
                add(f, folder / "src" / relative(dest), name + "::" + Path(dest).stem)
        lines = manifest(name) + ["[dependencies]"]
        for dep, path in extra.get("dependencies", {}).items():
            lines.append(f"{package(dep)} = {{ path = {QUOTE(str(src / path))} }}")
        (folder / "Cargo.toml").write_text("\n".join(lines) + "\n")

    root = ["[workspace]", 'resolver = "3"', 'members = ' + QUOTE(members)]
    for mode in ("dev", "release"):
        values = {"overflow-checks": True, **w.get(mode, {})}
        root += [f"[profile.{mode}]", *(f"{k} = {QUOTE(v)}" for k, v in values.items())]
    (out / "Cargo.toml").write_text("\n".join(root) + "\n")
    if "lock" in w:
        (out / "Cargo.lock").write_text((src / w["lock"]).read_text())
    (out / "crates.json").write_text(QUOTE({s: k for k, s in slugs.items()}, indent=2))
    (out / "targets.json").write_text(QUOTE(index, default=str, indent=2))
    commands = ["translate", "verify-translation"] if w.get("verify_translation") else ["translate"]
    flags = ["--config", config]
    if relax:
        expected = profile.get("optimization", {}).get("relax_inline_always", [])
        missing = {s.rsplit("::", 1)[0] for s in expected} - {m for _, m in jobs.values()}
        if missing or not expected:
            raise ValueError(f"missing configured inlining targets: {sorted(missing)}")
        flags.append("--relax-inlining")

    def process(job):
        dest, (source, module) = job
        for cmd in commands:
            subprocess.run([tool, cmd, source, dest, *flags, "--module", module], check=True)

    print(f"{len(targets)} targets, {len(jobs)} translated inputs", flush=True)
    with ThreadPoolExecutor(max_workers=10) as pool:
        list(pool.map(process, jobs.items()))


def main(args=None):
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("source", type=Path, help="project root containing Bazel packages")
    cli.add_argument("output", type=Path, help="new directory outside both source trees")
    cli.add_argument("--config", type=Path, required=True, metavar="FILE.toml",
                     help="translation profile with a [workspace] section")
    cli.add_argument("--tool", type=Path, default=PROJECT / "target/release/rt2rs",
                     help="path to the rt2rs executable")
    cli.add_argument("--group", action="append", default=[],
                     help="enable a configured group, repeat for more groups")
    cli.add_argument("--select", action="append", default=[], metavar="NAME=VALUE",
                     help="choose a dependency variant, repeat for more choices")
    cli.add_argument("--relax-inlining", action="store_true",
                     help="use ordinary inline hints at configured macro targets")
    opts = cli.parse_args(args)
    try:
        choices = dict(s.split("=", 1) for s in opts.select)
        generate(opts.source.resolve(), opts.output.resolve(), opts.config.resolve(),
                 opts.tool.resolve(), opts.group, choices, opts.relax_inlining)
    except (ValueError, KeyError, TypeError, SyntaxError, OSError, subprocess.CalledProcessError) as e:
        cli.error(str(e))


if __name__ == "__main__":
    main()
