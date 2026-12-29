#!/bin/sh
# Senza opzioni: solo produzione. Per una prova locale: --preview.
set -eu
cd "$(dirname "$0")/.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
fail() { echo "$*" >&2; exit 1; }
[ "$#" -le 1 ] || fail 'Uso: android/build.sh [--preview]'
case ${1-} in
    '')
        : "${ANDROID_KEYSTORE:?}" "${ANDROID_KEYSTORE_PASSWORD:?}" "${ANDROID_KEY_ALIAS:?}" "${ANDROID_CERT_SHA256:?}"
        [ -s "$ANDROID_KEYSTORE" ] || fail 'Keystore mancante o vuoto'
        case "$ANDROID_CERT_SHA256" in *[!0-9a-fA-F]*) fail 'ANDROID_CERT_SHA256 non valida';; esac
        [ "${#ANDROID_CERT_SHA256}" = 64 ] || fail 'ANDROID_CERT_SHA256 deve avere 64 cifre esadecimali'
        expected=$(printf %s "$ANDROID_CERT_SHA256" | tr A-F a-f)
        out="dist/DuckTerm-$v-android.apk"
        ;;
    --preview)
        key=$(mktemp -d)
        trap 'rm -rf "$key"' EXIT
        export ANDROID_KEYSTORE="$key/k.jks" ANDROID_KEYSTORE_PASSWORD=duckterm ANDROID_KEY_ALIAS=duckterm
        keytool -genkeypair -keystore "$ANDROID_KEYSTORE" -storepass duckterm -keypass duckterm -alias duckterm \
            -keyalg RSA -keysize 3072 -validity 30 -dname CN=DuckTerm-Preview
        out="dist/DuckTerm-$v-android-preview.apk"
        ;;
    *) fail 'Uso: android/build.sh [--preview]';;
esac
verifier=$(command -v apksigner || true)
if [ -z "$verifier" ]; then
    for tool in "${ANDROID_HOME:?}"/build-tools/*/apksigner; do
        if [ -x "$tool" ]; then verifier=$tool; fi
    done
fi
[ -n "$verifier" ] || fail 'apksigner non trovato'
rm -rf android/app/src/main/jniLibs
# Pagine da 16 KB: i telefoni recenti rifiutano le librerie allineate a 4.
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
cargo ndk -t arm64-v8a -t x86_64 -P 26 -o android/app/src/main/jniLibs build --release --locked --lib
# I depositi Maven ogni tanto rispondono «troppe richieste»: si riprova con calma.
n=1
until gradle -p android --no-daemon -q assembleRelease; do
    [ $n -lt 4 ] || exit 1
    sleep $((n * 45)); n=$((n + 1))
done
apk=android/app/build/outputs/apk/release/app-release.apk
# Non mascherare lo stato di apksigner con una pipeline. Esigere un solo firmatario.
report=$("$verifier" verify --print-certs "$apk")
if [ "${1-}" != --preview ]; then
    actual=$(printf '%s\n' "$report" | awk '/^Signer #[0-9]+ certificate SHA-256 digest: / {print tolower($NF)}')
    [ "$actual" = "$expected" ] || fail 'Certificato APK inatteso'
fi
mkdir -p dist
cp "$apk" "$out"
