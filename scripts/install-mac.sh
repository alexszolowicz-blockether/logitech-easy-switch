#!/bin/bash
# Builds, signs and installs everything on this Mac: the settings window in
# /Applications, and the daemon, started now and at every login.
set -euo pipefail
cd "$(dirname "$0")/.."

# A stable signature keeps macOS privacy permissions valid across rebuilds.
# Without a certificate the ad-hoc one ("-") works too, but macOS then asks for
# the permission again after every rebuild.
identity="${CODESIGN_IDENTITY:-}"
if [ -z "$identity" ]; then
    identity=-
    if security find-identity -v -p codesigning | grep -q "Developer ID Application"; then
        identity="Developer ID Application"
    fi
fi
label=com.blockether.lesd
bin="$HOME/.local/bin"
plist="$HOME/Library/LaunchAgents/$label.plist"

[ -f "$HOME/.config/logitech-easy-switch/config.toml" ] || { echo "missing ~/.config/logitech-easy-switch/config.toml, see README.md"; exit 1; }

cargo build --release --workspace
version="$(cargo pkgid -p logitech-easy-switch | sed 's/.*[#@]//')"
mkdir -p "$bin" "$(dirname "$plist")"
for name in les lesd; do
    # Replace the file instead of writing into it: macOS kills a running
    # program whose signed file changes underneath it.
    cp "target/release/$name" "$bin/$name.new"
    codesign --force --sign "$identity" --identifier "com.blockether.$name" "$bin/$name.new"
    mv -f "$bin/$name.new" "$bin/$name"
done

app="/Applications/Easy Switch.app"
staged="$(mktemp -d)/Easy Switch.app"
mkdir -p "$staged/Contents/MacOS" "$staged/Contents/Resources"
cp target/release/les-app "$staged/Contents/MacOS/les-app"
cp icon/icon.icns "$staged/Contents/Resources/icon.icns"
cat > "$staged/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>com.blockether.les.settings</string>
    <key>CFBundleName</key><string>Easy Switch</string>
    <key>CFBundleExecutable</key><string>les-app</string>
    <key>CFBundleIconFile</key><string>icon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
codesign --force --sign "$identity" "$staged"
if [ -e "$app" ] && [ "$(defaults read "$app/Contents/Info" CFBundleIdentifier)" != com.blockether.les.settings ]; then
    echo "$app is another application, not replacing it"
    exit 1
fi
rm -rf "$app"
mv "$staged" "$app"

cat > "$plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>$label</string>
    <key>ProgramArguments</key><array><string>$bin/lesd</string></array>
    <key>RunAtLoad</key><true/>
    <!-- Start it again if it fails, but not after Quit in its menu. -->
    <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
    <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
PLIST

launchctl bootout "gui/$UID/$label" 2>/dev/null || true
# bootout returns before the old daemon is gone.
while pgrep -xq lesd; do pkill -x lesd || true; sleep 0.2; done
launchctl bootstrap "gui/$UID" "$plist"
sleep 1
"$bin/les" status
