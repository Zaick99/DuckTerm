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
<key>NSAppleEventsUsageDescription</key><string>Un comando lanciato in DuckTerm vuole comandare un'altra applicazione.</string>
<key>NSLocalNetworkUsageDescription</key><string>DuckTerm si collega alle macchine della rete locale che indichi.</string>
</dict></plist>
P
dmg="dist/DuckTerm-$v-macos.dmg"
if [ -n "${APPLE_CERTIFICATE_BASE64:-}" ]; then
    # Il certificato sta in un portachiavi a parte, che sparisce alla fine.
    t=$(mktemp -d); k="$t/firma.keychain-db"; pw=$(uuidgen)
    trap 'security delete-keychain "$k" 2>/dev/null || true; rm -rf "$t"' EXIT
    (umask 077; printf %s "$APPLE_CERTIFICATE_BASE64" | base64 -D > "$t/c.p12")
    security create-keychain -p "$pw" "$k"
    security set-keychain-settings -lut 3600 "$k"
    security unlock-keychain -p "$pw" "$k"
    security import "$t/c.p12" -k "$k" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$pw" "$k" > /dev/null
    security list-keychains -d user -s "$k" login.keychain-db
    who=$(security find-identity -v -p codesigning "$k" | sed -n 's/.*"\(Developer ID Application: .*\)"/\1/p' | head -1)
    [ -n "$who" ] || { echo "::error::no Developer ID Application certificate in APPLE_CERTIFICATE_BASE64"; exit 1; }
    codesign --force --timestamp --options runtime --entitlements packaging/macos/entitlements.plist --sign "$who" "$app"
    codesign --verify --strict --deep "$app"
else
    # Firma ad hoc: senza, su Apple Silicon non parte affatto.
    echo "::warning::no APPLE_CERTIFICATE_BASE64 secret: macOS will ask to confirm the first launch"
    codesign --force --sign - "$app"
fi
python3 -m venv --clear target/dmgbuild
target/dmgbuild/bin/pip install --quiet --only-binary :all: --require-hashes -r packaging/macos/requirements.txt
rm -f "$dmg"
target/dmgbuild/bin/dmgbuild -s packaging/macos/window.py -D app="$app" DuckTerm "$dmg"
if [ -n "${APPLE_CERTIFICATE_BASE64:-}" ]; then
    codesign --force --timestamp --sign "$who" "$dmg"
    # Se Apple rifiuta, il motivo sta nel suo registro.
    xcrun notarytool submit "$dmg" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD" --wait --output-format json | tee "$t/esito.json"
    if ! grep -q '"status" *: *"Accepted"' "$t/esito.json"; then
        id=$(sed -n 's/.*"id" *: *"\([^"]*\)".*/\1/p' "$t/esito.json" | head -1)
        xcrun notarytool log "$id" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD" || true
        echo "::error::Apple did not accept the package"; exit 1
    fi
    xcrun stapler staple "$dmg"
    spctl --assess --type open --context context:primary-signature --verbose "$dmg"
fi
