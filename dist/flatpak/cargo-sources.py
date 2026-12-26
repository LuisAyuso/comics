#!/usr/bin/env python3
"""Writes the crates in a Cargo.lock as flatpak-builder sources, since the
build has no network: cargo-sources.py Cargo.lock cargo-sources.json"""

import json
import sys
import tomllib

REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"

with open(sys.argv[1], "rb") as f:
    packages = tomllib.load(f)["package"]

sources = []
for p in packages:
    source = p.get("source")
    if source is None:  # this repo's own crate
        continue
    name, version = p["name"], p["version"]
    if source != REGISTRY:
        sys.exit(f"{name} {version}: only crates.io crates are supported, not {source}")
    dest = f"cargo/vendor/{name}-{version}"
    sources += [
        {
            "type": "archive",
            "archive-type": "tar-gzip",
            "url": f"https://static.crates.io/crates/{name}/{name}-{version}.crate",
            "sha256": p["checksum"],
            "dest": dest,
        },
        {
            "type": "inline",
            "contents": json.dumps({"package": p["checksum"], "files": {}}),
            "dest": dest,
            "dest-filename": ".cargo-checksum.json",
        },
    ]
sources.append(
    {
        "type": "inline",
        "contents": '[source.crates-io]\nreplace-with = "vendored"\n\n'
        '[source.vendored]\ndirectory = "cargo/vendor"\n',
        "dest": "cargo",
        "dest-filename": "config.toml",
    }
)

with open(sys.argv[2], "w") as f:
    json.dump(sources, f, indent=1)
