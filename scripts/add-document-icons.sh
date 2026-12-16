#!/bin/sh
# Gives every document type in a bundled Folio.app its own icon from assets/DocumentIcons.
# `rune bundle` has no per-type icon setting, so run this after `rune bundle` and before signing:
#   scripts/add-document-icons.sh /path/to/Folio.app
set -eu

app=${1:?usage: scripts/add-document-icons.sh <Folio.app>}
root=$(cd "$(dirname "$0")/.." && pwd)
plist="$app/Contents/Info.plist"
pb=/usr/libexec/PlistBuddy

cp "$root"/assets/DocumentIcons/*.icns "$app/Contents/Resources/"

i=0
while ext=$("$pb" -c "Print :CFBundleDocumentTypes:$i:CFBundleTypeExtensions:0" "$plist" 2>/dev/null); do
  case $ext in
    markdown) icon=md ;;
    text) icon=txt ;;
    htm) icon=html ;;
    yml) icon=yaml ;;
    *) icon=$ext ;;
  esac
  test -f "$app/Contents/Resources/$icon.icns" || { echo "no document icon for .$ext" >&2; exit 1; }
  "$pb" -c "Delete :CFBundleDocumentTypes:$i:CFBundleTypeIconFile" "$plist" 2>/dev/null || true
  "$pb" -c "Add :CFBundleDocumentTypes:$i:CFBundleTypeIconFile string $icon.icns" "$plist"
  i=$((i + 1))
done

echo "Set document icons for $i file types in $app"
