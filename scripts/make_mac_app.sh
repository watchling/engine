#!/bin/sh
# Makes target/Watchling.app. macOS only asks for its permission to find devices on the network if it is an app
# that says why it wants to: https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy
set -eu
cd "$(dirname "$0")/.."
cargo build --release -p app -p watchling
app=target/Watchling.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp target/release/watchling-app target/release/watchling "$app/Contents/MacOS/"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>io.watchling.app</string>
  <key>CFBundleName</key><string>Watchling</string>
  <key>CFBundleExecutable</key><string>watchling-app</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSLocalNetworkUsageDescription</key><string>Watchling shows you every device on your network, and what is open on it. It only looks around after you said yes.</string>
  <key>NSBonjourServices</key><array><string>_services._dns-sd._udp</string></array>
</dict></plist>
PLIST
# ponytail: signed for this computer only. Others need a paid Apple account, see the open questions in the decision log.
codesign --force --sign - "$app/Contents/MacOS/watchling"
codesign --force --sign - "$app"
echo "Made $PWD/$app"
