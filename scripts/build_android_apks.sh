#!/usr/bin/env bash
# Builds and signs both GxMesh (phone) and GxQuest (Quest 3S) Release APKs using the
# Android SDK directly with:
#   - In-process Rust JNI library (`lib/arm64-v8a/libgxmesh.so`, zero ProcessBuilder/exec!)
#   - ONE consistent private Release Keystore (`~/.config/gx-signing/gx-release.jks`)
#   - APK Signature Scheme v2 + v3 (modern Play-Protect-clean signing, no debug cert!)
#   - Optional `GX_ANDROID_OAUTH_CLIENT_ID` reversed-client-ID intent-filter injection
#
# Usage: scripts/build_android_apks.sh <path-to-libgxmesh.so> [out-dir]
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NATIVE_LIB="${1:?Usage: build_android_apks.sh <libgxmesh.so> [out-dir]}"
VERSION="$(awk -F'"' '/^version = / {print $2; exit}' "$ROOT_DIR/Cargo.toml")"
OUT_DIR="${2:-$ROOT_DIR/dist/v${VERSION}}"

ANDROID_HOME="${ANDROID_HOME:-/opt/android-sdk}"
BUILD_TOOLS="${BUILD_TOOLS:-$ANDROID_HOME/build-tools/35.0.0}"
ANDROID_JAR="${ANDROID_JAR:-$ANDROID_HOME/platforms/android-35/android.jar}"

AAPT2="$BUILD_TOOLS/aapt2"
D8="$BUILD_TOOLS/d8"
ZIPALIGN="$BUILD_TOOLS/zipalign"
APKSIGNER="$BUILD_TOOLS/apksigner"

for tool in "$AAPT2" "$D8" "$ZIPALIGN" "$APKSIGNER" "$ANDROID_JAR"; do
  [ -e "$tool" ] || { echo "MISSING Android SDK component: $tool"; exit 1; }
done
[ -f "$NATIVE_LIB" ] || { echo "MISSING ARM64 JNI shared library: $NATIVE_LIB"; exit 1; }

WORK_DIR="$ROOT_DIR/target/android-apk-build"
rm -rf "$WORK_DIR"
mkdir -p "$WORK_DIR/classes" "$WORK_DIR/dex" "$OUT_DIR"

# 1. Permanent Release Keystore (strictly outside git repo; never debug.keystore!)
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
  echo "[android] Generated permanent Release Keystore at $KEYSTORE_PATH"
else
  echo "[android] Using permanent Release Keystore at $KEYSTORE_PATH"
fi

RELEASE_SHA1="$(keytool -list -v -keystore "$KEYSTORE_PATH" -storepass "$STORE_PASS" -alias "$KEY_ALIAS" 2>/dev/null | awk '/SHA1:/ {print $2; exit}')"
RELEASE_SHA256="$(keytool -list -v -keystore "$KEYSTORE_PATH" -storepass "$STORE_PASS" -alias "$KEY_ALIAS" 2>/dev/null | awk '/SHA256:/ {print $2; exit}')"
echo "[android] Release Signing SHA-1:   $RELEASE_SHA1"
echo "[android] Release Signing SHA-256: $RELEASE_SHA256"

# 2. Compile shared Java sources once against android-35
JAVA_SRCS=$(find "$ROOT_DIR/android/app/src/main/java" -name "*.java" ! -name "GxVpnService.java" | sort)
javac --release 11 -classpath "$ANDROID_JAR" -d "$WORK_DIR/classes" $JAVA_SRCS

# 3. Convert JVM bytecode to Dalvik classes.dex
CLASS_FILES=$(find "$WORK_DIR/classes" -name "*.class" | sort)
"$D8" --min-api 28 --lib "$ANDROID_JAR" --output "$WORK_DIR/dex" $CLASS_FILES

# 4. Compile shared resources once
mkdir -p "$WORK_DIR/res_flat"
"$AAPT2" compile --dir "$ROOT_DIR/android/app/src/main/res" -o "$WORK_DIR/res_flat/res.zip"

build_flavor() {
  local flavor="$1"
  local apk_name="$2"
  local src_manifest="$ROOT_DIR/android/app/src/$flavor/AndroidManifest.xml"
  local stage="$WORK_DIR/$flavor"
  mkdir -p "$stage/lib/arm64-v8a"

  local staged_manifest="$stage/AndroidManifest.xml"
  cp "$src_manifest" "$staged_manifest"

  # If GX_ANDROID_OAUTH_CLIENT_ID is supplied, inject Google's reversed-client-ID redirect scheme
  if [ -n "${GX_ANDROID_OAUTH_CLIENT_ID:-}" ]; then
    local prefix="${GX_ANDROID_OAUTH_CLIENT_ID%.apps.googleusercontent.com}"
    if [ -n "$prefix" ] && [ "$prefix" != "$GX_ANDROID_OAUTH_CLIENT_ID" ]; then
      sed -i "s|<!-- GX_OAUTH_REDIRECT_DATA_PLACEHOLDER -->|<data android:scheme=\"com.googleusercontent.apps.${prefix}\" android:path=\"/oauth2redirect\" />|" "$staged_manifest"
    fi
  fi

  "$AAPT2" link \
    -I "$ANDROID_JAR" \
    --manifest "$staged_manifest" \
    -R "$WORK_DIR/res_flat/res.zip" \
    --min-sdk-version 28 \
    --target-sdk-version 35 \
    --version-name "$VERSION" \
    -o "$stage/unaligned.apk"

  cp "$WORK_DIR/dex/classes.dex" "$stage/classes.dex"
  cp "$NATIVE_LIB" "$stage/lib/arm64-v8a/libgxmesh.so"
  chmod 644 "$stage/lib/arm64-v8a/libgxmesh.so"

  (cd "$stage" && zip -q -u unaligned.apk classes.dex && zip -q -0 -u unaligned.apk lib/arm64-v8a/libgxmesh.so)

  "$ZIPALIGN" -f -p 4 "$stage/unaligned.apk" "$stage/aligned.apk"
  "$APKSIGNER" sign \
    --ks "$KEYSTORE_PATH" \
    --ks-key-alias "$KEY_ALIAS" \
    --ks-pass "pass:$STORE_PASS" \
    --key-pass "pass:$KEY_PASS" \
    --v1-signing-enabled false \
    --v2-signing-enabled true \
    --v3-signing-enabled true \
    --out "$OUT_DIR/$apk_name" \
    "$stage/aligned.apk"

  "$APKSIGNER" verify --print-certs "$OUT_DIR/$apk_name"
  echo "[android] Built & verified Release APK: $OUT_DIR/$apk_name ($(du -h "$OUT_DIR/$apk_name" | cut -f1))"
}

FLAVOR_FILTER="${3:-all}"
if [ "$FLAVOR_FILTER" = "--phone-only" ] || [ "$FLAVOR_FILTER" = "phone" ]; then
  build_flavor "phone" "GxMesh-v${VERSION}.apk"
elif [ "$FLAVOR_FILTER" = "--quest-only" ] || [ "$FLAVOR_FILTER" = "quest" ]; then
  build_flavor "quest" "GxQuest-v${VERSION}.apk"
else
  build_flavor "phone" "GxMesh-v${VERSION}.apk"
  build_flavor "quest" "GxQuest-v${VERSION}.apk"
fi
