#!/bin/sh
# dist/DuckTerm-<versione>-ios.ipa, senza firma: la mette chi lo installa, col proprio Apple ID.
# Con «sim» prepara invece target/ios/Payload/DuckTerm.app per il simulatore.
set -eu
cd "$(dirname "$0")/../.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ "${1:-}" = sim ]; then p=iPhoneSimulator; [ "$(uname -m)" = x86_64 ] && t=x86_64-apple-ios || t=aarch64-apple-ios-sim; else t=aarch64-apple-ios; p=iPhoneOS; fi
export IPHONEOS_DEPLOYMENT_TARGET=15.0
cargo build --release --locked --bin DuckTerm --target "$t"
app=target/ios/Payload/DuckTerm.app
rm -rf target/ios; mkdir -p dist "$app"
cp "target/$t/release/DuckTerm" "$app/"
cp packaging/ios/*.png LICENSE THIRD-PARTY-NOTICES.md "$app/"
sed "s/VERSION/$v/" packaging/ios/Info.plist > "$app/Info.plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleSupportedPlatforms array" -c "Add :CFBundleSupportedPlatforms:0 string $p" "$app/Info.plist"
plutil -convert binary1 "$app/Info.plist"
[ "$p" = iPhoneOS ] || { codesign --force --sign - "$app"; exit 0; }
rm -f "dist/DuckTerm-$v-ios.ipa"
(cd target/ios && zip -qry "../../dist/DuckTerm-$v-ios.ipa" Payload)
