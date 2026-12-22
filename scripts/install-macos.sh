#!/usr/bin/env bash
set -euo pipefail

# Build, assemble, ad-hoc sign, and install KartaMD.app for the current user (no root needed).
# Usage: ./scripts/install-macos.sh [install-dir]
# Defaults to $KARTAMD_INSTALL_DIR or $HOME/apps.

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INSTALL_DIR="${1:-${KARTAMD_INSTALL_DIR:-$HOME/apps}}"
APP_SRC="$REPO_ROOT/target/release/KartaMD.app"
APP_DST="$INSTALL_DIR/KartaMD.app"

cd "$REPO_ROOT"

# Keep KARTAMD_VERSION / SCRAP_VERSION unset so local builds disable the GitHub auto-updater.
unset KARTAMD_VERSION SCRAP_VERSION

VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
echo "Building KartaMD $VERSION (release)..."
cargo build --release

echo "Assembling $APP_SRC..."
rm -rf "$APP_SRC"
mkdir -p "$APP_SRC/Contents/MacOS" "$APP_SRC/Contents/Resources"
cp target/release/kartamd "$APP_SRC/Contents/MacOS/kartamd"
chmod +x "$APP_SRC/Contents/MacOS/kartamd"
cp packaging/icons/kartamd.icns "$APP_SRC/Contents/Resources/kartamd.icns"
sed "s/VERSION/$VERSION/g" packaging/macos/Info.plist > "$APP_SRC/Contents/Info.plist"

echo "Installing to $APP_DST..."
mkdir -p "$INSTALL_DIR"
rm -rf "$APP_DST"
ditto "$APP_SRC" "$APP_DST"
xattr -cr "$APP_DST"
codesign --force --deep --sign - "$APP_DST"
codesign --verify --deep --strict "$APP_DST"

echo "Done! Launch with: open \"$APP_DST\""
