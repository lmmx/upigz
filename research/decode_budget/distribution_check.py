"""Verify the 0.1.5 registry files locally, without installing or executing a wheel."""

import base64
import csv
import email
import hashlib
import io
import json
from pathlib import Path
import struct
import subprocess
import sys
import tarfile
import zipfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
NAME = "upigz-0.1.5"
SOURCE = "82faf6d60cc887c1d3dec695ffca30dd523f5ca1"


def git(*args):
    """Read this release by object id."""
    return subprocess.check_output(["git", *args], cwd=ROOT)


def inventory(path):
    """Require the complete SHA-256 inventories from the two registry responses."""
    crate = json.loads((path / "crates.json").read_text())["version"]
    py = json.loads((path / "pypi.json").read_text())
    assert crate["num"] == py["info"]["version"] == "0.1.5"
    assert crate["crate"] == py["info"]["name"] == "upigz"
    assert not crate["yanked"] and len(py["urls"]) == 6
    items = {NAME + ".crate": crate["checksum"]}
    for f in py["urls"]:
        assert not f["yanked"] and f["url"].startswith("https://files.pythonhosted.org/")
        n = f["filename"]
        assert Path(n).name == n and n.startswith(NAME) and n not in items
        assert (path / n).stat().st_size == f["size"]
        items[n] = f["digests"]["sha256"]
    for name, sha in items.items():
        assert hashlib.sha256((path / name).read_bytes()).hexdigest() == sha
    return dict(sorted(items.items()))


def rust_package(path):
    """Repackage the actual commit and compare every member including Cargo metadata."""
    sys.path.insert(0, str(ROOT / "bench"))
    import release

    crate = (path / (NAME + ".crate")).read_bytes()
    published = release.members(crate)
    assert json.loads(published[".cargo_vcs_info.json"])["git"] == {"sha1": SOURCE}
    assert published == release.package(SOURCE, root=ROOT)[2]
    return len(published)


def source_package(path):
    """Check PKG-INFO and all tracked files, including both manifests, docs and tests."""
    with tarfile.open(path / (NAME + ".tar.gz")) as t:
        seen = set()
        for member in t:
            assert member.isfile() and member.name.startswith(NAME + "/")
            name = member.name.split("/", 1)[1]
            assert name not in seen
            seen.add(name)
            content = t.extractfile(member).read()
            if name == "PKG-INFO":
                info = email.message_from_bytes(content)
                assert info["Name"] == "upigz" and info["Version"] == "0.1.5"
            else:
                assert git("show", SOURCE + ":" + name) == content
        assert len(seen) == 23 and "PKG-INFO" in seen
        assert (
            set(git("ls-tree", "-r", "--name-only", SOURCE, "src", "tests").decode().splitlines())
            <= seen
        )
        return len(seen) - 1


def check_wheel(path):
    """Rehash every recorded file and compare the native header with the wheel tag."""
    with zipfile.ZipFile(path) as z:
        files = z.namelist()
        assert z.testzip() is None and len(files) == len(set(files))
        record = NAME + ".dist-info/RECORD"
        seen = set()
        for name, key, size in csv.reader(io.StringIO(z.read(record).decode())):
            assert name not in seen
            seen.add(name)
            if name == record:
                assert not key and not size
                continue
            data = z.read(name)
            sha = base64.urlsafe_b64encode(hashlib.sha256(data).digest()).rstrip(b"=").decode()
            assert key == "sha256=" + sha and len(data) == int(size)
        assert seen == set(files)
        info = email.message_from_bytes(z.read(NAME + ".dist-info/METADATA"))
        assert info["Name"] == "upigz" and info["Version"] == "0.1.5"
        (exe,) = [n for n in files if n.startswith(NAME + ".data/scripts/")]
        assert z.getinfo(exe).external_attr >> 16 & 0o111
        program = z.read(exe)
        filename = path.name
        if "manylinux" in filename:
            assert program[:6] == b"\x7fELF\x02\x01"
            arch = {62: "x86_64", 183: "aarch64"}[struct.unpack_from("<H", program, 18)[0]]
            platform = "linux"
        elif "macosx" in filename:
            assert program[:4] == b"\xcf\xfa\xed\xfe"
            arch = {0x1000007: "x86_64", 0x100000C: "arm64"}[
                struct.unpack_from("<I", program, 4)[0]
            ]
            platform = "macos"
        else:
            assert program.startswith(b"MZ") and "win_amd64" in filename
            offset = struct.unpack_from("<I", program, 60)[0]
            assert program[offset : offset + 6] == b"PE\0\0\x64\x86"
            arch = "amd64"
            platform = "windows"
        assert filename.endswith("_" + arch + ".whl")
        assert exe == NAME + ".data/scripts/upigz" + (".exe" if platform == "windows" else "")
        return platform + "-" + arch


def main():
    """Read downloaded public files and retain only the pinned identities."""
    if not __debug__:
        sys.exit("Enable assertions for archive verification")
    path = Path(sys.argv[1])
    for tag in ["v0.1.5", "py-0.1.5"]:
        assert git("rev-parse", tag + "^{commit}").decode().strip() == SOURCE
    files = inventory(path)
    targets = sorted(check_wheel(path / f) for f in files if f.endswith(".whl"))
    assert len(set(targets)) == len(targets) == 5
    print(
        json.dumps(
            dict(
                source=SOURCE,
                sha256=files,
                crate_files=rust_package(path),
                sdist_tracked_files=source_package(path),
                wheel_targets=targets,
            ),
            indent=2,
        )
    )


if __name__ == "__main__":
    main()
