#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo metadata --format-version 1 --locked |
  python3 -c 'import json, sys
packages = json.load(sys.stdin)["packages"]
for p in sorted(packages, key=lambda p: (p["name"], p["version"])):
    if p["source"]:
        print(p["name"], p["version"], p["license"] or "see its source", sep="\t")' >crates/service/src/licences.txt
