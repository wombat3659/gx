#!/usr/bin/env bash
# Builds and verifies ALL 5 Build Matrix targets for gx v0.9.5:
#   1. dist/v0.9.5/gx.exe              (x86_64-pc-windows-gnu via cargo zigbuild)
#   2. dist/v0.9.5/gx-linux-x86_64     (x86_64-unknown-linux-gnu)
#   3. dist/v0.9.5/GxMesh-v0.9.5.apk   (Android phone Release APK, in-process JNI libgxmesh.so)
#   4. dist/v0.9.5/GxQuest-v0.9.5.apk  (Meta Quest 3S Release APK, in-process JNI libgxmesh.so)
#   5. dist/v0.9.5/gx-android-aarch64  (Termux / Android ARM64 CLI)
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(awk -F'"' '/^version = / {print $2; exit}' "$ROOT_DIR/Cargo.toml")"
OUT_DIR="$ROOT_DIR/dist/v${VERSION}"
mkdir -p "$OUT_DIR"

cd "$ROOT_DIR"

# Ensure permanent Release Keystore exists BEFORE Rust compilation so its public SHA-1 can be
# embedded cleanly via GX_ANDROID_RELEASE_SHA1 for the Settings OAuth helper card!
KEYSTORE_PATH="${GX_RELEASE_KEYSTORE:-$HOME/.config/gx-signing/gx-release.jks}"
KEY_ALIAS="${GX_RELEASE_KEY_ALIAS:-gxmesh-release}"
KEY_PASS="${GX_RELEASE_KEY_PASS:-gxmesh-release-store-key}"
STORE_PASS="${GX_RELEASE_STORE_PASS:-gxmesh-release-store-key}"
if [ ! -f "$KEYSTORE_PATH" ]; then
  mkdir -p "$(dirname "$KEYSTORE_PATH")"
  chmod 700 "$(dirname "$KEYSTORE_PATH")"
  keytool -genkeypair -v \
    -keystore "$KEYSTORE_PATH" \
    -storepass "$STORE_PASS" \
    -alias "$KEY_ALIAS" \
    -keypass "$KEY_PASS" \
    -keyalg RSA -keysize 4096 -validity 10000 \
    -dname "CN=GxMesh,OU=Apps,O=GxMesh,C=US" >/dev/null 2>&1
  chmod 600 "$KEYSTORE_PATH"
fi
export GX_ANDROID_RELEASE_SHA1="$(keytool -list -v -keystore "$KEYSTORE_PATH" -storepass "$STORE_PASS" -alias "$KEY_ALIAS" 2>/dev/null | awk '/SHA1:/ {print $2; exit}')"
echo "=== Release Signing SHA-1: ${GX_ANDROID_RELEASE_SHA1} ==="

echo "=== [1/5] Building Linux x86_64 (gx-linux-x86_64) ==="
cargo build --release --target x86_64-unknown-linux-gnu --bin gx
cp "target/x86_64-unknown-linux-gnu/release/gx" "$OUT_DIR/gx-linux-x86_64"
echo "--- Linux dynamic deps (must have zero zstd/lzma/bz2/zlib .so) ---"
readelf -d "$OUT_DIR/gx-linux-x86_64" | grep NEEDED || true

echo "=== [2/5] Building Windows x86_64 (gx.exe via cargo zigbuild) ==="
cargo zigbuild --release --target x86_64-pc-windows-gnu --bin gx
cp "target/x86_64-pc-windows-gnu/release/gx.exe" "$OUT_DIR/gx.exe"
echo "--- Windows DLL imports (must have zero zstd/lzma/bz2/zlib .dll) ---"
objdump -p "$OUT_DIR/gx.exe" | grep "DLL Name:" || true

echo "=== [3/5] Building Android ARM64 CLI (gx-android-aarch64) + In-Process JNI (libgxmesh.so) ==="
if [ -z "${ANDROID_NDK_HOME:-}" ] && [ -d "${ANDROID_HOME:-/opt/android-sdk}/ndk" ]; then
  ANDROID_NDK_HOME="$(ls -d "${ANDROID_HOME:-/opt/android-sdk}"/ndk/* | sort -V | tail -n 1)"
  export ANDROID_NDK_HOME
fi
export LIBZ_SYS_STATIC=1
cargo ndk -t arm64-v8a --platform 28 build --release -p gx-cli --bin gx
cargo ndk -t arm64-v8a --platform 28 build --release -p gx-android-jni --lib
cp "target/aarch64-linux-android/release/gx" "$OUT_DIR/gx-android-aarch64"
JNI_LIB="target/aarch64-linux-android/release/libgxmesh.so"
echo "--- Android ARM64 JNI exports (must export Java_com_gxmesh_app_GxNativeBridge_*) ---"
nm -D "$JNI_LIB" | grep "Java_com_gxmesh_app_GxNativeBridge" || { echo "MISSING JNI EXPORTS!"; exit 1; }
echo "--- Android ARM64 JNI dynamic deps ---"
readelf -d "$JNI_LIB" | grep NEEDED || true

echo "=== [4/5 & 5/5] Building & Signing Release GxMesh & GxQuest APKs (v2+v3) ==="
bash "$ROOT_DIR/scripts/build_android_apks.sh" "$JNI_LIB" "$OUT_DIR"

echo "=== Generating SHA256SUMS.txt ==="
(cd "$OUT_DIR" && sha256sum gx.exe gx-linux-x86_64 GxMesh-v${VERSION}.apk GxQuest-v${VERSION}.apk gx-android-aarch64 > SHA256SUMS.txt)
cat "$OUT_DIR/SHA256SUMS.txt"
