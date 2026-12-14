#!/usr/bin/env bash
# Fetch the prebuilt PDFium dylib Folio loads at runtime.
#
# Usage:
#   scripts/fetch-pdfium.sh            # fetch into third_party/pdfium (gitignored)
#
# The binary is downloaded from bblanchon/pdfium-binaries and pinned to a known Chromium
# PDFium build. Override the build with PDFIUM_BUILD=chromium/<n> if you need a newer one.
#
# Folio looks for libpdfium.dylib in this order:
#   1. $FOLIO_PDFIUM_LIB (a full path to the dylib, or a directory containing it)
#   2. Alongside the executable, then Contents/Resources and Contents/Frameworks inside a bundle
#   3. third_party/pdfium/lib/ in the repository (and ancestors of the executable / cwd)
#   4. The system library path (Pdfium::bind_to_system_library)
#
# When packaging with `rune bundle`, run this script first: rune.toml stages
# third_party/pdfium/lib/libpdfium.dylib into Contents/Resources/libpdfium.dylib.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST="${FOLIO_PDFIUM_DIR:-$ROOT/third_party/pdfium}"
BUILD="${PDFIUM_BUILD:-chromium/8206}"

case "$(uname -s)" in
  Darwin)
    case "$(uname -m)" in
      arm64|x86_64) ARCHIVE="pdfium-mac-univ.tgz" ;;
      *) echo "error: unsupported macOS architecture: $(uname -m)" >&2; exit 1 ;;
    esac
    LIB_NAME="libpdfium.dylib"
    ;;
  Linux)
    case "$(uname -m)" in
      x86_64) ARCHIVE="pdfium-linux-x64.tgz" ;;
      aarch64|arm64) ARCHIVE="pdfium-linux-arm64.tgz" ;;
      *) echo "error: unsupported Linux architecture: $(uname -m)" >&2; exit 1 ;;
    esac
    LIB_NAME="libpdfium.so"
    ;;
  *)
    echo "error: unsupported platform $(uname -s); download PDFium manually and set FOLIO_PDFIUM_LIB" >&2
    exit 1
    ;;
esac

URL="https://github.com/bblanchon/pdfium-binaries/releases/download/${BUILD}/${ARCHIVE}"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo "Downloading ${URL}"
curl --fail --location --silent --show-error "$URL" --output "$TMP/$ARCHIVE"
rm -rf "$DEST"
mkdir -p "$DEST"
tar -xzf "$TMP/$ARCHIVE" -C "$DEST"

if [[ ! -f "$DEST/lib/$LIB_NAME" ]]; then
  echo "error: archive did not contain lib/$LIB_NAME" >&2
  exit 1
fi

echo "PDFium installed at $DEST/lib/$LIB_NAME"
echo
echo "Run Folio from the repo, or with FOLIO_PDFIUM_LIB=\"$DEST/lib/$LIB_NAME\"."
echo "Before \`rune bundle\`, keep this file in place: rune.toml bundles it into Contents/Resources."
