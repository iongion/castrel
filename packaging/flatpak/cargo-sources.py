#!/usr/bin/env python3
"""Write cargo-sources.json, the vendored crates for an offline Flatpak build (Flathub builds have no
network), from Cargo.lock. Same output as flatpak-builder-tools' flatpak-cargo-generator for a
lock file with crates.io packages only, with the standard library alone.

    python3 packaging/flatpak/cargo-sources.py Cargo.lock packaging/flatpak/cargo-sources.json
"""

import json
import sys
import tomllib

CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
VENDOR = "cargo/vendor"


def main(lock_path: str, out_path: str) -> None:
    with open(lock_path, "rb") as lock:
        packages = tomllib.load(lock)["package"]
    sources = []
    for package in packages:
        source = package.get("source")
        if source is None:
            continue  # this workspace's own crates
        if source != CRATES_IO:
            sys.exit(f"{package['name']}: only crates.io sources are handled, not {source}")
        name, version, checksum = package["name"], package["version"], package["checksum"]
        dest = f"{VENDOR}/{name}-{version}"
        sources.append(
            {
                "type": "archive",
                "archive-type": "tar-gzip",
                "url": f"https://static.crates.io/crates/{name}/{name}-{version}.crate",
                "sha256": checksum,
                "dest": dest,
            }
        )
        sources.append(
            {
                "type": "inline",
                "contents": json.dumps({"package": checksum, "files": {}}),
                "dest": dest,
                "dest-filename": ".cargo-checksum.json",
            }
        )
    sources.append(
        {
            "type": "inline",
            "contents": (
                '[source.vendored-sources]\ndirectory = "cargo/vendor"\n\n'
                '[source.crates-io]\nreplace-with = "vendored-sources"\n'
            ),
            "dest": "cargo",
            "dest-filename": "config.toml",
        }
    )
    with open(out_path, "w") as out:
        json.dump(sources, out, indent=4)
        out.write("\n")
    print(f"{out_path}: {len(sources) // 2} crates")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2])
