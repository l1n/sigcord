#!/usr/bin/env bash
# Wrap a built guild-desktop in a macOS app, sigcord.app, so it shows
# up in Spotlight, Launchpad and Finder, keeps a Dock icon, posts system
# notifications, and asks for the camera and microphone as itself.
#
#   apps/desktop/bundle.sh BINARY [DEST]   (DEST defaults to /Applications/sigcord.app,
#                                           which an admin account can write without sudo)
#
# The app is put together next to the binary, signed (ad hoc), then copied
# into place. A copy already running keeps running on its old files until
# it quits.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
bin="$1"
dest="${2:-/Applications/sigcord.app}"
stage_dir="$(dirname "$bin")/bundle"
app="$stage_dir/sigcord.app"
c="$app/Contents"

rm -rf "$app"
# Bundles under any other name here are leftovers (signal-guilds.app, from
# before the rename, had Flutter's icon). They share our bundle id, so
# macOS may show their icon on our notifications: unregister and remove.
lsr=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
for old in "$stage_dir"/*.app; do
  [ -d "$old" ] && [ "$old" != "$app" ] || continue
  [ -x "$lsr" ] && "$lsr" -u "$old" 2>/dev/null || true
  rm -rf "$old"
done
mkdir -p "$c/MacOS" "$c/Resources"
# Copy-on-write clones: instant, and the build's own files stay as they are.
/bin/cp -c "$bin" "$c/MacOS/guild-desktop"
if [ -d "$root/assets/twemoji/72x72" ]; then
  mkdir -p "$c/Resources/twemoji"
  /bin/cp -c -R "$root/assets/twemoji/72x72" "$c/Resources/twemoji/"
fi
# Remove background's model and its notice (DESIGN.md, Making sticker packs).
# The model comes from the checked cache (scripts/cutout-model.sh).
mkdir -p "$c/Resources/cutout"
/bin/cp -c "$root/assets/cutout/NOTICE" "$root/assets/cutout/LICENSE-APACHE-2.0" "$c/Resources/cutout/"
/bin/cp -c "$("$root/scripts/cutout-model.sh" path)" "$c/Resources/cutout/silueta.onnx"

# The icon: sigcord's, rounded for macOS (scripts/app-icon.py), made once.
src="$root/apps/desktop/AppIcon-1024.png"
icns="$stage_dir/AppIcon.icns"
if [ -f "$src" ] && { [ ! -f "$icns" ] || [ "$src" -nt "$icns" ]; }; then
  set_dir="$stage_dir/AppIcon.iconset"
  rm -rf "$set_dir"; mkdir -p "$set_dir"
  for s in 16 32 128 256 512; do
    sips -z $s $s "$src" --out "$set_dir/icon_${s}x${s}.png" >/dev/null
    sips -z $((s * 2)) $((s * 2)) "$src" --out "$set_dir/icon_${s}x${s}@2x.png" >/dev/null
  done
  iconutil -c icns "$set_dir" -o "$icns"
  rm -rf "$set_dir"
fi
[ -f "$icns" ] && /bin/cp "$icns" "$c/Resources/AppIcon.icns"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/Cargo.toml" | head -1)"
cat > "$c/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>sigcord</string>
  <key>CFBundleName</key><string>sigcord</string>
  <key>CFBundleExecutable</key><string>guild-desktop</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleIdentifier</key><string>org.signalguilds.desktop</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$(date +%Y%m%d.%H%M)</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.social-networking</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSCameraUsageDescription</key><string>Your camera is used only when you turn on video in a call.</string>
  <key>NSMicrophoneUsageDescription</key><string>Your microphone is used for calls and voice messages.</string>
  <key>NSLocationUsageDescription</key><string>Used only if you turn on sigcord’s friend map and share with someone: your location goes to the friends you chose, end-to-end encrypted through Signal.</string>
  <key>NSLocationWhenInUseUsageDescription</key><string>Used only if you turn on sigcord’s friend map and share with someone: your location goes to the friends you chose, end-to-end encrypted through Signal.</string>
</dict>
</plist>
PLIST

codesign --force --sign - --identifier org.signalguilds.desktop "$app" 2>/dev/null

# Into place: the old copy moves aside first, so a running one is untouched.
mkdir -p "$(dirname "$dest")"
rm -rf "$dest.old"
[ -e "$dest" ] && mv "$dest" "$dest.old"
/bin/cp -c -R "$app" "$dest"
rm -rf "$dest.old"
# Tell Launch Services and Spotlight now rather than whenever they look
# (not for publish-update.sh's copy, NO_REGISTER=1: it isn't to be opened).
if [ "${NO_REGISTER:-0}" != 1 ]; then
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$dest" 2>/dev/null || true
  mdimport "$dest" 2>/dev/null || true
fi
echo "$dest"
