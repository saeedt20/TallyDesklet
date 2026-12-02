#!/usr/bin/python3
"""Rootless package staging/build; debian/rules uses the same installer."""
import argparse
from email.parser import Parser
import gzip
import hashlib
import os
import json
from pathlib import Path
import shutil
import subprocess
import tomllib
import tempfile

ROOT = Path(__file__).resolve().parent.parent
APP_VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
PREVIEW_GALLERY = f"https://github.com/saeedt20/TallyDesklet/blob/v{APP_VERSION}/docs/examples/README.md"
PREVIEW_IMAGES = f"https://raw.githubusercontent.com/saeedt20/TallyDesklet/v{APP_VERSION}/docs/examples/"


def command(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def package_version():
    version = command("dpkg-parsechangelog", "-S", "Version")
    if version.rsplit("-", 1)[0] != APP_VERSION:
        raise SystemExit("debian/changelog version must match Cargo.toml")
    return version


def crate_licenses(folder):
    host = next(line.split()[1] for line in command("rustc", "-vV").splitlines() if line.startswith("host:"))
    cargo = json.loads(command("cargo", "metadata", "--locked", "--offline",
                              "--format-version", "1", "--filter-platform", host))
    catalog = []
    for package in sorted(cargo["packages"], key=lambda p: (p["name"], p["version"])):
        if package["source"] is None:
            continue
        name = f'{package["name"]}-{package["version"]}'
        catalog.append(f'{name}: {package["license"] or "See accompanying license"}')
        source = Path(package["manifest_path"]).parent
        files = {path for path in source.iterdir() if path.is_file() and
                 path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"))}
        if package["license_file"]:
            files.add(source / package["license_file"])
        for path in files:
            target = folder / name / path.name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, target)
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "DEPENDENCIES").write_text("\n".join(catalog) + "\n")


def stage(destination, binary):
    destination.mkdir(parents=True, exist_ok=True)
    font_source = ROOT / "data/fonts/vazirmatn"
    font_target = destination / "usr/share/tallydesklet/data/fonts/vazirmatn"
    shutil.copytree(font_source, font_target, dirs_exist_ok=True)
    launcher = destination / "usr/bin/tallydesklet"
    launcher.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(binary, launcher)
    launcher.chmod(0o755)
    # Existing Mint Meter login entries can use the same native executable.
    alias = launcher.with_name("mint-meter")
    if not alias.is_symlink() or alias.readlink() != Path("tallydesklet"):
        alias.unlink(missing_ok=True)
        alias.symlink_to("tallydesklet")
    for source, target in (("data/tallydesklet.desktop", "usr/share/applications/tallydesklet.desktop"),
                           ("data/icons/tallydesklet.svg", "usr/share/icons/hicolor/scalable/apps/tallydesklet.svg"),
                           ("debian/copyright", "usr/share/doc/tallydesklet/copyright")):
        path = destination / target
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / source, path)
    documentation = destination / "usr/share/doc/tallydesklet"
    for name in ("README.md", "README.fa.md"):
        source = ROOT / name
        if name == "README.fa.md" and not source.is_file():
            continue
        readme = source.read_text(encoding="utf-8")
        readme = readme.replace("](docs/examples/README.md)", f"]({PREVIEW_GALLERY})")
        readme = readme.replace("](docs/examples/", f"]({PREVIEW_IMAGES}")
        readme = readme.replace('src="docs/examples/', f'src="{PREVIEW_IMAGES}')
        readme = readme.replace('src="data/icons/tallydesklet.svg"',
                                'src="../../icons/hicolor/scalable/apps/tallydesklet.svg"')
        (documentation / name).write_text(readme, encoding="utf-8")
    shutil.copyfile(ROOT / "data/icons/tallydesklet.svg",
                    destination / "usr/share/icons/hicolor/scalable/apps/mint-meter.svg")
    (documentation / "changelog.Debian.gz").write_bytes(
        gzip.compress((ROOT / "debian/changelog").read_bytes(), mtime=0))
    # Test captures and resource reports contain machine-specific readings.
    # Ship only the public project documentation, never the whole docs tree.
    public_docs = documentation / "docs"
    public_docs.mkdir(parents=True, exist_ok=True)
    for name in ("BUILD_SPEC.md", "DESIGN.md", "TESTING.md", "RELEASING.md", "USAGE.md", "RELEASE_NOTES.md"):
        shutil.copyfile(ROOT / "docs" / name, public_docs / name)
    if (ROOT / "LICENSE").exists():
        shutil.copyfile(ROOT / "LICENSE", documentation / "LICENSE")
    crate_licenses(documentation / "rust-licenses")
    man = destination / "usr/share/man/man1/tallydesklet.1.gz"
    man.parent.mkdir(parents=True, exist_ok=True)
    man.write_bytes(gzip.compress((ROOT / "data/tallydesklet.1").read_bytes(), mtime=0))
    (man.parent / "mint-meter.1.gz").write_bytes(
        gzip.compress(b".so man1/tallydesklet.1\n", mtime=0))


def build(executable):
    version = package_version()
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    arch = command("dpkg", "--print-architecture")
    artifact = dist / f"tallydesklet_{version}_{arch}.deb"
    with tempfile.TemporaryDirectory(prefix="tallydesklet-build-") as temp:
        dest = Path(temp)
        stage(dest, executable)
        control_dir = dest / "DEBIAN"
        control_dir.mkdir()
        paragraphs = (ROOT / "debian/control").read_text().split("\n\n")
        source, binary = (Parser().parsestr(v) for v in paragraphs[:2])
        shared = command("dpkg-shlibdeps", "-O", f"-e{dest / 'usr/bin/tallydesklet'}").removeprefix("shlibs:Depends=")
        extra = [dep.strip() for dep in binary["Depends"].split(",") if "${" not in dep]
        deps = ", ".join([shared, *extra])
        total = sum(p.stat().st_size for p in dest.rglob("*") if p.is_file() and not p.is_symlink())
        control = (f"Package: tallydesklet\nVersion: {version}\nArchitecture: {arch}\n"
                   f"Section: {source['Section']}\nPriority: optional\nMaintainer: {source['Maintainer']}\n"
                   f"Depends: {deps}\nInstalled-Size: {(total+1023)//1024}\nDescription: {binary['Description']}\n")
        for field in ("Conflicts", "Replaces", "Provides", "Suggests"):
            if binary[field]:
                control += f"{field}: {binary[field].replace('${binary:Version}', version)}\n"
        (control_dir / "control").write_text(control)
        hashes = []
        for path in sorted(dest.rglob("*")):
            if path.is_file() and not path.is_symlink() and control_dir not in path.parents:
                hashes.append(f"{hashlib.md5(path.read_bytes()).hexdigest()}  {path.relative_to(dest)}")
        (control_dir / "md5sums").write_text("\n".join(hashes) + "\n")
        epoch = int(os.environ.get("SOURCE_DATE_EPOCH", command("dpkg-parsechangelog", "-S", "Timestamp")))
        for path in dest.rglob("*"):
            os.utime(path, (epoch, epoch), follow_symlinks=False)
            if path.is_symlink():
                continue
            if path.is_dir():
                path.chmod(0o755)
            elif path not in (dest / "usr/bin/tallydesklet", dest / "usr/bin/mint-meter"):
                path.chmod(0o644)
        dest.chmod(0o755)
        os.utime(dest, (epoch, epoch))
        subprocess.run(["dpkg-deb", "--root-owner-group", "--build", str(dest), str(artifact)], check=True,
                       env={**os.environ, "SOURCE_DATE_EPOCH": str(epoch)})
    checksum = hashlib.sha256(artifact.read_bytes()).hexdigest()
    (dist / "SHA256SUMS").write_text(f"{checksum}  {artifact.name}\n")
    subprocess.run(["dpkg-deb", "--info", str(artifact)], check=True)
    print(f"Built {artifact}\nSHA-256: {checksum}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--stage", type=Path)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/tallydesklet")
    parser.add_argument("--check-version", action="store_true")
    args = parser.parse_args()
    package_version()
    if args.stage:
        stage(args.stage, args.binary.resolve(strict=True))
    elif not args.check_version:
        build(args.binary.resolve(strict=True))
