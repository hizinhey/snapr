#!/usr/bin/env bash
# Build snapr and wrap it into dist/snapr.app (+ .zip and .dmg).
#
#   scripts/package-macos.sh                 # Apple Silicon (host arch), ad-hoc signed
#   UNIVERSAL=1 scripts/package-macos.sh     # arm64 + x86_64 (needs both rustup targets installed)
#   SIGN_IDENTITY="Developer ID Application: Name (TEAMID)" scripts/package-macos.sh
#
# The script never installs anything and never launches the app.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# rustup installed through Homebrew is keg-only; add it if cargo is not already on PATH.
if ! command -v cargo >/dev/null 2>&1; then
  export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
fi

APP_NAME="snapr"
BUNDLE_ID="com.snapr.app"          # also the LaunchAgent label used by launch_at_login
MIN_MACOS="14.0"
SIGN_IDENTITY="${SIGN_IDENTITY:--}" # "-" = ad-hoc
VERSION="$(sed -n 's/^version *= *"\(.*\)"/\1/p' snapr-macos/Cargo.toml | head -n1)"
[ -n "$VERSION" ] || { echo "cannot read version from snapr-macos/Cargo.toml" >&2; exit 1; }

DIST="$ROOT/dist"
APP="$DIST/$APP_NAME.app"

echo "==> Building snapr $VERSION (release)"
if [ "${UNIVERSAL:-0}" = "1" ]; then
  for t in aarch64-apple-darwin x86_64-apple-darwin; do
    if ! rustup target list --installed | grep -qx "$t"; then
      echo "missing rustup target $t; install it first: rustup target add $t" >&2
      exit 1
    fi
    cargo build --release -p snapr-macos --target "$t"
  done
  BIN_TMP="$(mktemp -d)"
  trap 'rm -rf "$BIN_TMP"' EXIT
  lipo -create \
    "target/aarch64-apple-darwin/release/snapr" \
    "target/x86_64-apple-darwin/release/snapr" \
    -output "$BIN_TMP/snapr"
  BIN="$BIN_TMP/snapr"
  ARCH_LABEL="universal"
else
  cargo build --release -p snapr-macos
  BIN="target/release/snapr"
  ARCH_LABEL="$(uname -m)"
fi

echo "==> Assembling $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/$APP_NAME"
chmod 755 "$APP/Contents/MacOS/$APP_NAME"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleExecutable</key><string>${APP_NAME}</string>
  <key>CFBundleIdentifier</key><string>${BUNDLE_ID}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>${APP_NAME}</string>
  <key>CFBundleDisplayName</key><string>${APP_NAME}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>${MIN_MACOS}</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>snapr ${VERSION}</string>
</dict>
</plist>
PLIST
plutil -lint "$APP/Contents/Info.plist"

echo "==> Signing (identity: $SIGN_IDENTITY)"
if [ "$SIGN_IDENTITY" = "-" ]; then
  codesign --force --sign - --identifier "$BUNDLE_ID" "$APP"
else
  codesign --force --sign "$SIGN_IDENTITY" --identifier "$BUNDLE_ID" \
    --options runtime --timestamp "$APP"
fi
codesign --verify --strict --verbose=2 "$APP"

echo "==> Archives"
ZIP="$DIST/${APP_NAME}-${VERSION}-${ARCH_LABEL}.zip"
DMG="$DIST/${APP_NAME}-${VERSION}-${ARCH_LABEL}.dmg"
rm -f "$ZIP" "$DMG"
ditto -c -k --keepParent "$APP" "$ZIP"
hdiutil create -quiet -volname "$APP_NAME" -srcfolder "$APP" -ov -format UDZO "$DMG"

echo
echo "Done:"
ls -lh "$ZIP" "$DMG" | awk '{print "  " $5 "  " $9}'
echo "  $APP"
