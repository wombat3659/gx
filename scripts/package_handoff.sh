#!/usr/bin/env bash
# Packages a clean, zero-secret source snapshot of gx (dynamic version from Cargo.toml) for Google Drive handoff
# (excludes target/, dist/, .git/objects bloat, keystores, and temporary files).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(awk -F'"' '/^version = / {print $2; exit}' "$ROOT_DIR/Cargo.toml")"
OUT_ZIP="${1:-$ROOT_DIR/dist/v${VERSION}/gx-v${VERSION}-src.zip}"
mkdir -p "$(dirname "$OUT_ZIP")"

cd "$ROOT_DIR"
python3 scripts/audit_secrets.py .

rm -f "$OUT_ZIP"
git archive --format=zip --prefix="gx-v${VERSION}/" HEAD -o "$OUT_ZIP"
echo "[handoff] Packaged clean source archive: $OUT_ZIP ($(du -h "$OUT_ZIP" | cut -f1))"
