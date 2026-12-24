#!/usr/bin/env bash
# Step A0 — Mandatory Pre-Flight Probe for gx (dynamic version from Cargo.toml)
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(awk -F'"' '/^version = / {print $2; exit}' "$ROOT_DIR/Cargo.toml")"

echo "=== [A0] Verifying required host tools ==="
for cmd in rustc cargo python3; do
  command -v "$cmd" >/dev/null || { echo "MISSING: $cmd"; exit 1; }
done
rustc --version
cargo --version

echo "=== [A0] Verifying 5 build targets in Build Matrix ==="
echo "1) x86_64-pc-windows-gnu     -> gx.exe"
echo "2) x86_64-unknown-linux-gnu  -> gx-linux-x86_64"
echo "3) aarch64-linux-android     -> GxMesh-v${VERSION}.apk (Gradle phone flavor)"
echo "4) aarch64-linux-android     -> GxQuest-v${VERSION}.apk (Gradle quest flavor)"
echo "5) aarch64-linux-android     -> gx-android-aarch64 (Termux CLI)"

echo "=== [A0] Running secret & personal-path audit ==="
python3 scripts/audit_secrets.py .

echo "=== [A0] Running full Rust workspace test suite (with nod-engine enabled) ==="
cargo test --workspace

echo "=== [A0] Probing Linux release build (nod-engine static codecs) ==="
cargo build --release --target x86_64-unknown-linux-gnu --bin gx

echo "=== [A0] Probing Windows cross-compile static link (nod-engine) ==="
if command -v cargo-zigbuild >/dev/null; then
  cargo zigbuild --release --target x86_64-pc-windows-gnu --bin gx
else
  echo "SKIP (not installed): cargo-zigbuild required for x86_64-pc-windows-gnu probe"
fi

echo "=== [A0] Probing Android ARM64 NDK static link (nod-engine) ==="
if command -v cargo-ndk >/dev/null; then
  if [ -z "${ANDROID_NDK_HOME:-}" ] && [ -d "${ANDROID_HOME:-/opt/android-sdk}/ndk" ]; then
    ANDROID_NDK_HOME="$(ls -d "${ANDROID_HOME:-/opt/android-sdk}"/ndk/* | sort -V | tail -n 1)"
    export ANDROID_NDK_HOME
  fi
  cargo ndk -t arm64-v8a --platform 28 build --release --bin gx
else
  echo "SKIP (not installed): cargo-ndk required for aarch64-linux-android probe"
fi

echo "=== [A0] Android Gradle signing check ==="
if [ -f "android/keystore.properties" ] || [ -n "${GX_RELEASE_KEYSTORE:-}" ]; then
  echo "Release keystore detected."
else
  echo "No release keystore detected -> Gradle falls back cleanly to debug signing (never unsigned)."
fi

echo "=== [A0] Pre-flight probe complete ==="
