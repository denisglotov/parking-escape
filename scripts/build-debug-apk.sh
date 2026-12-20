#!/usr/bin/env bash
set -euo pipefail

# Build a debug APK with an isolated application ID (org.dymka.debug.parkingescape) so it
# can coexist with the Google Play release version on the same device.
# Note: cargo-quad-apk uses the last segment of package_name ("parkingescape") as the native
# library name to load in MainActivity.java (System.loadLibrary("parkingescape")), which must match
# the crate name libparkingescape.so.

PROJECT_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CARGO_TOML="${PROJECT_ROOT}/Cargo.toml"

if [ -z "${ANDROID_HOME:-}" ]; then
  export ANDROID_HOME="/opt/homebrew/share/android-commandlinetools"
fi

# Backup and restore Cargo.toml on exit (success or failure)
cp "$CARGO_TOML" "${CARGO_TOML}.bak"
trap 'mv "${CARGO_TOML}.bak" "$CARGO_TOML"' EXIT

# Patch package_name and label for the debug variant (portable across macOS and Linux)
sed -i.tmp \
  -e 's/^package_name = "org\.dymka\.parkingescape"$/package_name = "org.dymka.debug.parkingescape"/' \
  -e 's/^label = "Parking Escape"$/label = "Parking Escape (Debug)"/' \
  "$CARGO_TOML"
rm -f "${CARGO_TOML}.tmp"

echo "==> Building debug APK (org.dymka.debug.parkingescape)..."
cargo quad-apk build

DEBUG_BIN_DIR="${PROJECT_ROOT}/target/android-artifacts/debug/bin/parkingescape"
FINAL_APK_PATH="${PROJECT_ROOT}/target/android-artifacts/debug/apk/parkingescape-debug.apk"
if [ -f "${DEBUG_BIN_DIR}/AndroidManifest.xml" ]; then
  python3 "${PROJECT_ROOT}/scripts/patch-android.py" "$DEBUG_BIN_DIR"

  # Re-link, 16 KB align, and sign the debug APK so patched manifest and MainActivity are packaged
  BUILD_TOOLS_DIR="${ANDROID_HOME}/build-tools/36.0.0"
  if [ ! -d "$BUILD_TOOLS_DIR" ]; then
    BUILD_TOOLS_DIR=$(ls -d "${ANDROID_HOME}/build-tools/"* 2>/dev/null | tail -n 1)
  fi
  ANDROID_JAR="${ANDROID_HOME}/platforms/android-36/android.jar"
  if [ ! -f "$ANDROID_JAR" ]; then
    ANDROID_JAR=$(ls "${ANDROID_HOME}/platforms/android-"*/android.jar 2>/dev/null | tail -n 1)
  fi

  TMP_DIR="${PROJECT_ROOT}/target/android-artifacts/debug/apk_patch_tmp"
  rm -rf "$TMP_DIR"
  mkdir -p "$TMP_DIR" "$(dirname "$FINAL_APK_PATH")"

  "${BUILD_TOOLS_DIR}/aapt2" compile --dir "${PROJECT_ROOT}/res" -o "$TMP_DIR/compiled_res.zip"
  "${BUILD_TOOLS_DIR}/aapt2" link -o "$TMP_DIR/unaligned.apk" \
    -I "$ANDROID_JAR" \
    --manifest "${DEBUG_BIN_DIR}/AndroidManifest.xml" \
    "$TMP_DIR/compiled_res.zip"

  (cd "$DEBUG_BIN_DIR" && zip -q -u "$TMP_DIR/unaligned.apk" classes.dex)
  if [ -d "${DEBUG_BIN_DIR}/lib" ]; then
    (cd "$DEBUG_BIN_DIR" && zip -q -r -0 -u "$TMP_DIR/unaligned.apk" lib)
  fi

  "${BUILD_TOOLS_DIR}/zipalign" -f -P 16 4 "$TMP_DIR/unaligned.apk" "$TMP_DIR/aligned.apk"

  DEBUG_KEYSTORE="${HOME}/.android/debug.keystore"
  if [ ! -f "$DEBUG_KEYSTORE" ]; then
    mkdir -p "${HOME}/.android"
    keytool -genkeypair -v -keystore "$DEBUG_KEYSTORE" -storepass android \
      -alias androiddebugkey -keypass android -keyalg RSA -keysize 2048 -validity 10000 \
      -dname "CN=Android Debug,O=Android,C=US"
  fi
  "${BUILD_TOOLS_DIR}/apksigner" sign --ks "$DEBUG_KEYSTORE" \
    --ks-pass pass:android --key-pass pass:android --ks-key-alias androiddebugkey \
    --out "$FINAL_APK_PATH" "$TMP_DIR/aligned.apk"

  rm -rf "$TMP_DIR"
  echo "==> Debug APK ready: $FINAL_APK_PATH"
  echo "    Install with: adb install -r $FINAL_APK_PATH"
else
  BUILD_APK_PATH="${PROJECT_ROOT}/target/android-artifacts/debug/apk/parkingescape.apk"
  if [ -f "$BUILD_APK_PATH" ]; then
    mv "$BUILD_APK_PATH" "$FINAL_APK_PATH"
    echo "==> Debug APK ready: $FINAL_APK_PATH"
    echo "    Install with: adb install -r $FINAL_APK_PATH"
  else
    echo "==> Build finished. Check target/android-artifacts/debug/ for output."
  fi
fi
