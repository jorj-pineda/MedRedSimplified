#!/bin/sh
# Wraps the worker in an app that has the App Sandbox entitlement and no network entitlement.
set -e
cd "$(dirname "$0")"
app=target/release/Probe.app/Contents
mkdir -p "$app/MacOS"
cp target/release/network-blocking "$app/MacOS/probe"
cat > "$app/Info.plist" <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>test.medred.network-blocking</string><key>CFBundleExecutable</key><string>probe</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>
P
cat > target/sandbox.entitlements <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>com.apple.security.app-sandbox</key><true/></dict></plist>
P
codesign --force --sign - --entitlements target/sandbox.entitlements target/release/Probe.app
codesign --display --entitlements - target/release/Probe.app
