#!/usr/bin/env python3
# Copyright 2026 Matias Miranda Noriega (NullPtrError)
# SPDX-License-Identifier: MPL-2.0

"""Packs the released programs `pave` as wheels for PyPI, so that `pip install pave-cli` works.

    python scripts/python-wheels.py <version> <folder with the archives> <folder for the wheels>

A wheel has the program and no Python code. It needs no compiler and no dependencies. The same
archives give the same wheels, byte for byte.
"""

import base64
import hashlib
import re
import struct
import sys
import tarfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPOSITORY = "https://github.com/nullptrerror/pave-core"
NAME = "pave_cli"

# The oldest glibc of the programs for Linux, which .github/workflows/release.yml builds with.
GLIBC = (2, 28)


def files_of(archive):
    """The files of an archive by their names, without folders."""
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as z:
            return {Path(i.filename).name: z.read(i) for i in z.infolist() if not i.is_dir()}
    with tarfile.open(archive) as t:
        return {Path(m.name).name: t.extractfile(m).read() for m in t.getmembers() if m.isfile()}


def oldest_macos(program):
    """The oldest version of macOS that a program runs on, from its load commands."""
    magic, commands = struct.unpack_from("<I12xI", program)
    assert magic == 0xFEEDFACF, "not a 64-bit Mach-O file"
    offset = 32
    for _ in range(commands):
        command, size = struct.unpack_from("<II", program, offset)
        if command in (0x24, 0x32):  # LC_VERSION_MIN_MACOSX, LC_BUILD_VERSION
            at = offset + (8 if command == 0x24 else 12)
            version = struct.unpack_from("<I", program, at)[0]
            major, minor = version >> 16, version >> 8 & 0xFF
            # Since macOS 11, tags only count the first number.
            return (major, 0) if major >= 11 else (major, minor)
        offset += size
    raise ValueError("the program does not say which macOS it needs")


def platform_tag(target, program):
    """The tag for the systems that a program runs on (PEP 425, 600, 656)."""
    processor = target.split("-")[0]
    if target.endswith("linux-gnu"):
        needed = max(tuple(map(int, v.split(b"."))) for v in re.findall(rb"GLIBC_(\d+\.\d+)", program))
        assert needed <= GLIBC, f"{target} needs glibc {needed}"
        return f"manylinux_{GLIBC[0]}_{GLIBC[1]}_{processor}"
    if target.endswith("linux-musl"):
        assert b"/lib/ld-musl" not in program, f"{target} is not static"
        return f"musllinux_1_1_{processor}"
    if target.endswith("apple-darwin"):
        major, minor = oldest_macos(program)
        return f"macosx_{major}_{minor}_{'arm64' if processor == 'aarch64' else processor}"
    return {"x86_64-pc-windows-msvc": "win_amd64", "aarch64-pc-windows-msvc": "win_arm64"}[target]


def metadata(version):
    lines = f"""\
Metadata-Version: 2.4
Name: pave-cli
Version: {version}
Summary: Accessibility checker for PDFs: PDF/UA, WCAG 2.2, ADA and Section 508
Author: Matias Miranda Noriega (NullPtrError)
License-Expression: MPL-2.0
License-File: LICENSE
License-File: THIRD-PARTY-LICENSES.txt
Keywords: pdf,accessibility,a11y,pdf-accessibility,accessibility-checker,pdf-ua,wcag,ada,section-508,screen-reader
Project-URL: Homepage, https://pave.nxf.ai
Project-URL: Source, {REPOSITORY}
Project-URL: Documentation, {REPOSITORY}/blob/main/docs/findings.md
Project-URL: Changelog, {REPOSITORY}/blob/main/CHANGELOG.md
Project-URL: Issues, {REPOSITORY}/issues
Classifier: Environment :: Console
Classifier: Operating System :: MacOS
Classifier: Operating System :: Microsoft :: Windows
Classifier: Operating System :: POSIX :: Linux
Classifier: Programming Language :: Rust
Classifier: Topic :: Software Development :: Quality Assurance
Classifier: Topic :: Text Processing
Requires-Python: >=3.8
Description-Content-Type: text/markdown
"""
    return lines + "\n" + (ROOT / "crates/pave-cli/README.md").read_text(encoding="utf-8")


def write_wheel(path, files):
    """Writes a wheel. `files` has pairs of a name and the content."""
    info = files[-1][0].split("/")[0]
    rows = [
        f"{name},sha256={base64.urlsafe_b64encode(hashlib.sha256(data).digest()).decode().rstrip('=')},{len(data)}"
        for name, data in files
    ]
    record = "\n".join([*rows, f"{info}/RECORD,,", ""]).encode()
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as wheel:
        for name, data in [*files, (f"{info}/RECORD", record)]:
            entry = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            entry.compress_type = zipfile.ZIP_DEFLATED
            entry.create_system = 3  # Unix, for the permissions
            entry.external_attr = (0o100755 if "/scripts/" in name else 0o100644) << 16
            wheel.writestr(entry, data)


def main():
    version, archives, out = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
    out.mkdir(parents=True, exist_ok=True)
    prefix = f"pave-v{version}-"
    found = sorted(p for p in archives.iterdir() if p.name.startswith(prefix))
    if not found:
        raise SystemExit(f"There is no archive of version {version} in {archives}")
    description = metadata(version).encode()
    for archive in found:
        target = re.sub(r"\.(zip|tar\.gz)$", "", archive.name[len(prefix):])
        content = files_of(archive)
        program = next(name for name in ("pave.exe", "pave") if name in content)
        tag = f"py3-none-{platform_tag(target, content[program])}"
        info = f"{NAME}-{version}.dist-info"
        wheel = f"Wheel-Version: 1.0\nGenerator: python-wheels.py\nRoot-Is-Purelib: false\nTag: {tag}\n"
        path = out / f"{NAME}-{version}-{tag}.whl"
        write_wheel(path, [
            (f"{NAME}-{version}.data/scripts/{program}", content[program]),
            (f"{info}/licenses/LICENSE", content["LICENSE"]),
            (f"{info}/licenses/THIRD-PARTY-LICENSES.txt", content["THIRD-PARTY-LICENSES.txt"]),
            (f"{info}/METADATA", description),
            (f"{info}/WHEEL", wheel.encode()),
        ])
        print(f"{path.name}  {path.stat().st_size / 1e6:.1f} MB")


main()
