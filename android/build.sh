#!/bin/sh
# dist/DuckTerm-<versione>-android.apk. Servono ANDROID_HOME, ANDROID_NDK_HOME, cargo-ndk e Gradle.
set -eu
cd "$(dirname "$0")/.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rm -rf android/app/src/main/jniLibs
# Pagine da 16 KB: i telefoni recenti rifiutano le librerie allineate a 4.
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
cargo ndk -t arm64-v8a -t x86_64 -P 26 -o android/app/src/main/jniLibs build --release --lib
key=
if [ -z "${ANDROID_KEYSTORE:-}" ]; then
    # Chiave usa e getta: l'APK si installa, ma non aggiorna una copia firmata con un'altra.
    key=$(mktemp -d)
    export ANDROID_KEYSTORE="$key/k.jks" ANDROID_KEYSTORE_PASSWORD=duckterm ANDROID_KEY_ALIAS=duckterm
    keytool -genkeypair -keystore "$ANDROID_KEYSTORE" -storepass duckterm -keypass duckterm -alias duckterm \
        -keyalg RSA -keysize 3072 -validity 10000 -dname CN=DuckTerm 2>/dev/null
fi
# I depositi Maven ogni tanto rispondono «troppe richieste»: si riprova con calma.
n=1
until gradle -p android --no-daemon -q assembleRelease; do
    [ $n -lt 4 ] || exit 1
    sleep $((n * 45)); n=$((n + 1))
done
mkdir -p dist
cp android/app/build/outputs/apk/release/app-release.apk "dist/DuckTerm-$v-android.apk"
[ -z "$key" ] || rm -rf "$key"
