"""Check the offline Flatpak package inputs before downloading the SDK."""

import base64
import json
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def check_cargo():
    lock = tomllib.loads((ROOT / "src-tauri/Cargo.lock").read_text())
    sources = json.loads((ROOT / "flatpak/cargo-sources.json").read_text())
    archives = {s["dest"]: s for s in sources if s["type"] == "archive"}
    checksums = {
        s["dest"]: json.loads(s["contents"])["package"]
        for s in sources if s.get("dest-filename") == ".cargo-checksum.json"
    }
    commits = {(s["url"], s["commit"]) for s in sources if s["type"] == "git"}
    for package in lock["package"]:
        source = package.get("source", "")
        if source.startswith("git+"):
            repo, _, commit = source[4:].partition("#")
            if (repo.split("?")[0], commit) not in commits:
                yield source
        elif source.startswith("registry+"):
            name = package["name"]
            crate = f"{name}-{package['version']}"
            dest = f"cargo/vendor/{crate}"
            archive = archives.get(dest, {})
            url = f"https://static.crates.io/crates/{name}/{crate}.crate"
            if (archive.get("url") != url or archive.get("sha256") != package["checksum"]
                    or checksums.get(dest) != package["checksum"]):
                yield crate


def check_node():
    lock = json.loads((ROOT / "package-lock.json").read_text())
    sources = json.loads((ROOT / "flatpak/node-sources.json").read_text())
    files = {s["url"]: s for s in sources if s["type"] == "file"}
    index = {}
    for source in sources:
        if source["type"] == "inline" and "/index-v5/" in source["dest"]:
            entry = json.loads(source["contents"].split("\t", 1)[1])
            index[entry["metadata"]["url"]] = entry["integrity"]
    for package in lock["packages"].values():
        if "resolved" not in package or package.get("link"):
            continue
        url = package["resolved"]
        algorithm, encoded = package["integrity"].split("-", 1)
        digest = base64.b64decode(encoded).hex()
        if files.get(url, {}).get(algorithm) != digest or index.get(url) != package["integrity"]:
            yield url


if __name__ == "__main__":
    missing = sorted(set(check_cargo()) | set(check_node()))
    if missing:
        raise SystemExit("Update the Flatpak offline sources for:\n" + "\n".join(missing))
    print("Flatpak sources match Cargo.lock and package-lock.json.")
