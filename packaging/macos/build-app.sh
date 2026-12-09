#!/usr/bin/env bash
# Arma "El poderoso OBS.app" a partir del binario compilado.
# Uso: packaging/macos/build-app.sh <version> <binario> <carpeta-salida>
set -euo pipefail
VERSION="$1"
BIN="$2"
OUT="$3"
APP="$OUT/El poderoso OBS.app"
DIR="$(cd "$(dirname "$0")" && pwd)"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/el-poderoso-obs"
chmod +x "$APP/Contents/MacOS/el-poderoso-obs"
sed "s/__VERSION__/$VERSION/g" "$DIR/Info.plist" > "$APP/Contents/Info.plist"
printf 'APPL????' > "$APP/Contents/PkgInfo"
plutil -lint "$APP/Contents/Info.plist"
echo "$APP"
