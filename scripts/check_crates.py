#!/usr/bin/env python3
"""Checks the crates against `ci/crate-architecture.toml`: who uses whom, outside code, and sizes. From Remparto."""

import json
import subprocess
import sys
import tomllib
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent


def problems(manifest: dict, packages: list[dict]) -> tuple[list[str], list[str]]:
    rules = {rule["name"]: rule for rule in manifest["packages"]}
    layers, wrong, close = manifest["layers"], [], []
    for missing in rules.keys() - {package["name"] for package in packages}:
        wrong.append(f"{missing}: in the manifest, but there is no such crate")
    for package in packages:
        name, folder = package["name"], Path(package["manifest_path"]).parent
        rule = rules.get(name)
        if rule is None:
            wrong.append(f"{name}: not in the manifest")
            continue
        if folder != REPO / rule["path"]:
            wrong.append(f"{name}: is in {folder}, not in {rule['path']}")
        # Also what only its tests use.
        for used in sorted({dependency["name"] for dependency in package["dependencies"]}):
            other = rules.get(used)
            if other is None:
                if used not in rule.get("allowed_external_dependencies", []):
                    wrong.append(f"{name}: uses {used}, which is not ours")
            elif layers[rule["layer"]] < layers[other["layer"]]:
                wrong.append(f"{name}: uses {used}, from a layer above")
            elif used not in rule["allowed_internal_dependencies"]:
                wrong.append(f"{name}: uses {used}, which the manifest doesn't allow")
        lines = sum(len(file.read_text().splitlines()) for file in (folder / "src").rglob("*.rs"))
        most = manifest["source_ceilings"][rule["layer"]]
        if lines > most:
            wrong.append(f"{name}: {lines} lines, and {most} is the most")
        elif lines * 100 > most * manifest["warning_percent"]:
            close.append(f"{name}: {lines} lines, of {most} at most")
        lints = tomllib.loads((folder / "Cargo.toml").read_text()).get("lints", {})
        if lints != {"workspace": True}:
            wrong.append(f"{name}: needs `[lints] workspace = true`, or nothing forbids `unwrap` there")
    return sorted(wrong), sorted(close)


if __name__ == "__main__":
    manifest = tomllib.loads((REPO / "ci/crate-architecture.toml").read_text())
    if manifest["schema_version"] != 1:
        sys.exit("ci/crate-architecture.toml: unknown schema_version")
    metadata = subprocess.run(["cargo", "metadata", "--offline", "--no-deps", "--format-version", "1"], cwd=REPO, check=True, capture_output=True).stdout
    wrong, close = problems(manifest, json.loads(metadata)["packages"])
    for line in close:
        print(f"getting large: {line}")
    for line in wrong:
        print(f"wrong: {line}")
    sys.exit(1 if wrong else print("the crates are as they should be"))
