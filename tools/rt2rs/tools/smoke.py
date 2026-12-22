#!/usr/bin/env python3
"""Exercise translated binaries on synthetic inputs. No D-Bus connection or service start."""
import argparse
from pathlib import Path
import struct
import subprocess
import tempfile
import zlib


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def test(bin_dir):
    invoked = set()

    def run(name, *args, data=b"", status=0):
        p = subprocess.run([bin_dir / name, *args], input=data, capture_output=True, timeout=120)
        require(p.returncode == status, f"{name} returned {p.returncode}, expected {status}: {p.stderr[:400]!r}")
        invoked.add(name)
        return p.stdout

    for name in ("hard", "examples_chunks_tests", "examples_ray_tracer_tests", "flaws"):
        run(name)
    if (bin_dir / "wire_checks").is_file():
        run("wire_checks")
        print("Offline D-Bus checks passed", flush=True)
    print("Rounding, slice processing and ray tracer assertions passed", flush=True)
    elf = run("examples_exprc_cli", data=b"1 2 add 7 mul neg\n")
    require(elf.startswith(b"\x7fELF\x02\x01") and elf[18:20] == b">\x00", "expected x86-64 ELF")
    run("examples_exprc_cli", data=b"unknown\n", status=1)
    print("Expression compiler returned an ELF image and rejected invalid syntax", flush=True)

    def render(*args, data=b""):
        ppm = run(*args, data=data)
        require(ppm[:12] == b"P6 16 9 255\n" and len(ppm) == 444, "wrong image format")
        return sum(ppm[12:]) // 432

    plain = render("demo", "plain", "stairs", "16", "9")
    fast = render("demo", "fast", "stairs", "16", "9")
    saved = run("demo", "save", "stairs", "16", "9")
    claim = render("claim", data=saved)
    desk = render("demo", "fast", "desk", "16", "9")
    require(10 < plain < 245 and max(abs(plain-fast), abs(plain-claim), abs(desk-78)) < 4,
            f"unexpected image means {plain}, {fast}, {claim}, {desk}")
    print(f"Mean pixel bytes for plain, fast, reloaded and large scenes: {plain}, {fast}, {claim}, {desk}", flush=True)

    payload = (bytes(range(256)) + b"rt2rs" * 55) * 155
    run("round_trip", "portable round trip" * 16)
    for level in (0, 1, 6, 10):
        compressed = run("compress", str(level), data=payload)
        require(zlib.decompress(compressed) == payload, f"compress level {level}")
    stream = zlib.compress(payload)
    require(run("decompress", data=stream) == payload, "decompress")
    require(run("sized", str(len(payload)), data=stream) == payload, "sized")
    run("sized", "2", data=stream, status=3)
    run("decompress", data=b"bad stream", status=2)
    sample = payload[:384]
    blob = zlib.compress(sample)
    frame = lambda b: struct.pack("<I", len(b)) + b
    require(run("reference", data=frame(blob)) == frame(sample), "reference decoder")
    with tempfile.NamedTemporaryFile(dir=bin_dir, prefix="driver-input-") as file:
        file.write(payload)
        file.flush()
        result = run("driver", "compress-zlib", "6", str(len(payload)), file.name)
        require(zlib.decompress(result) == payload, "driver")
    print("All six zlib executables passed, including interoperability and error cases")
    print(f"Exercised {len(invoked)} distinct executable targets")
    return sorted(invoked)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("bin_dir", type=Path, help="native target/release directory")
    test(cli.parse_args().bin_dir.resolve())
