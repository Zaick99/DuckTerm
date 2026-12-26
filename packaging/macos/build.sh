#!/bin/sh
# dist/DuckTerm-<versione>-macos.dmg, universale, dai due eseguibili già compilati.
set -eu
cd "$(dirname "$0")/../.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=target/dmg/DuckTerm.app
rm -rf target/dmg; mkdir -p dist "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/DuckTerm" target/*-apple-darwin/release/DuckTerm
cp assets/duck.icns "$app/Contents/Resources/DuckTerm.icns"
cp LICENSE THIRD-PARTY-NOTICES.md "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>DuckTerm</string>
<key>CFBundleIdentifier</key><string>net.zaick.duckterm</string>
<key>CFBundleExecutable</key><string>DuckTerm</string>
<key>CFBundleIconFile</key><string>DuckTerm</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$v</string>
<key>CFBundleVersion</key><string>$v</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSLocalNetworkUsageDescription</key><string>DuckTerm si collega alle macchine della rete locale che indichi.</string>
</dict></plist>
P
# Firma ad hoc: senza, su Apple Silicon non parte affatto.
codesign --force --sign - "$app"
ln -s /Applications target/dmg/Applications
hdiutil create -quiet -volname DuckTerm -srcfolder target/dmg -ov -format UDZO "dist/DuckTerm-$v-macos.dmg"
