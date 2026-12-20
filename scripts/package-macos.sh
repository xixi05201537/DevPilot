#!/bin/bash
# Package each native slice of the already-built universal app, leaving the updater ZIP untouched.
set -euo pipefail
app=${1:?Expected path to DevPilot.app}
out=${2:-artifacts}
mkdir -p "$out"
tmp=$(mktemp -d)
mount="$tmp/mount"
cleanup() {
  if [[ -d "$mount/DevPilot.app" ]]; then hdiutil detach "$mount" || return; fi
  rm -rf "$tmp"
}
trap cleanup EXIT
binary=Contents/MacOS/devpilot
lipo "$app/$binary" -verify_arch arm64 x86_64
codesign --verify --deep --strict "$app"
for arch in arm64 x86_64; do
  if [[ "$arch" == arm64 ]]; then chip=Apple-Silicon; else chip=Intel; fi
  stage="$tmp/$arch"
  bundle="$stage/DevPilot.app"
  image="$out/DevPilot-macOS-$chip.dmg"
  mkdir "$stage"
  ditto "$app" "$bundle"
  lipo "$app/$binary" -thin "$arch" -output "$bundle/$binary"
  chmod 755 "$bundle/$binary"
  codesign --force --sign - "$bundle"
  ln -s /Applications "$stage/Applications"
  hdiutil create -volname "DevPilot $chip" -srcfolder "$stage" -fs HFS+ -format UDZO "$image"
  hdiutil verify "$image"
  mkdir -p "$mount"
  hdiutil attach -readonly -nobrowse -mountpoint "$mount" "$image"
  test "$(readlink "$mount/Applications")" = /Applications
  test -x "$mount/DevPilot.app/$binary"
  test "$(lipo -archs "$mount/DevPilot.app/$binary")" = "$arch"
  codesign --verify --deep --strict "$mount/DevPilot.app"
  hdiutil detach "$mount"
  echo "Verified $image ($arch)"
done
