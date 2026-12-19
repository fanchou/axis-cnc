#!/bin/sh
set -eu

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: cargo not found in PATH ($PATH)" >&2
  exit 1
fi

NATIVE_DIR="${PROJECT_DIR}/../native"
TARGET_DIR="${CARGO_TARGET_DIR:-${NATIVE_DIR}/target}"
FRAMEWORKS_DIR="${BUILT_PRODUCTS_DIR}/${FRAMEWORKS_FOLDER_PATH}"
DEST="${FRAMEWORKS_DIR}/libcnc_engine.dylib"
mkdir -p "${FRAMEWORKS_DIR}"

WANT_ARM64=0
WANT_X86_64=0
for arch in ${ARCHS:-$(uname -m)}; do
  case "$arch" in
    arm64) WANT_ARM64=1 ;;
    x86_64) WANT_X86_64=1 ;;
  esac
done

HAVE_ARM64=0
HAVE_X86_64=0
if command -v rustup >/dev/null 2>&1; then
  INSTALLED=$(rustup target list --installed)
  echo "$INSTALLED" | grep -q "^aarch64-apple-darwin$" && HAVE_ARM64=1 || true
  echo "$INSTALLED" | grep -q "^x86_64-apple-darwin$" && HAVE_X86_64=1 || true
fi

if [ "$WANT_ARM64" -eq 1 ] && [ "$WANT_X86_64" -eq 1 ] && [ "$HAVE_ARM64" -eq 1 ] && [ "$HAVE_X86_64" -eq 1 ]; then
  echo "Building universal libcnc_engine.dylib (arm64 + x86_64)..."
  cargo build --manifest-path "${NATIVE_DIR}/Cargo.toml" --locked --release --target aarch64-apple-darwin --target-dir "${TARGET_DIR}"
  cargo build --manifest-path "${NATIVE_DIR}/Cargo.toml" --locked --release --target x86_64-apple-darwin --target-dir "${TARGET_DIR}"
  lipo -create \
    "${TARGET_DIR}/aarch64-apple-darwin/release/libcnc_engine.dylib" \
    "${TARGET_DIR}/x86_64-apple-darwin/release/libcnc_engine.dylib" \
    -output "${DEST}"
else
  echo "Building native libcnc_engine.dylib ($(uname -m))..."
  cargo build --manifest-path "${NATIVE_DIR}/Cargo.toml" --locked --release --target-dir "${TARGET_DIR}"
  cp -f "${TARGET_DIR}/release/libcnc_engine.dylib" "${DEST}"
fi

install_name_tool -id "@rpath/libcnc_engine.dylib" "${DEST}"
codesign --force --sign "${EXPANDED_CODE_SIGN_IDENTITY:--}" --timestamp=none "${DEST}"
echo "Bundled ${DEST}"
