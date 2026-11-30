#!/usr/bin/env python3
"""Fail when a Tauri Rust crate and its npm package differ in major.minor.

`tauri build` refuses to bundle in that state, but plain CI (cargo test,
vite build) never runs it — so the mismatch only surfaced at release time.
Run after `pnpm install`.
"""
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
PAIRS = {
    "tauri": "@tauri-apps/api",
    "tauri-plugin-dialog": "@tauri-apps/plugin-dialog",
    "tauri-plugin-fs": "@tauri-apps/plugin-fs",
    "tauri-plugin-opener": "@tauri-apps/plugin-opener",
    "tauri-plugin-process": "@tauri-apps/plugin-process",
    "tauri-plugin-updater": "@tauri-apps/plugin-updater",
}

lock = (ROOT / "src-tauri" / "Cargo.lock").read_text()
crates = dict(re.findall(r'name = "([^"]+)"\nversion = "([^"]+)"', lock))

bad = []
for crate, pkg in PAIRS.items():
    pj = ROOT / "node_modules" / pkg / "package.json"
    if crate not in crates or not pj.exists():
        continue
    rust = crates[crate]
    js = json.loads(pj.read_text())["version"]
    ok = rust.split(".")[:2] == js.split(".")[:2]
    print(f"{'ok ' if ok else 'BAD'} {crate} {rust}  vs  {pkg} {js}")
    if not ok:
        bad.append(crate)

if bad:
    sys.exit("Tauri crate/npm versions differ in major.minor (tauri build will refuse): " + ", ".join(bad))
