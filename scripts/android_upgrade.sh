#!/usr/bin/env bash
# Install the previous APK, leave data in it, install the new one over it and check that both survive.
# Needs a running emulator whose image allows "adb root". Usage: android_upgrade.sh OLD.apk NEW.apk VERSION
set -euo pipefail
old=$1 new=$2 version=$3
app=net.zaick.duckterm
data=/data/data/$app/files/DuckTerm
fail() { echo "::error::$*"; adb logcat -b crash -d | tail -40; exit 1; }
start() {
  adb shell am start -W -n "$app/.DuckTermActivity" > /dev/null
  sleep "${SETTLE:-20}"
  adb shell pidof "$app" > /dev/null || fail "$1 closed by itself"
}

adb root > /dev/null; sleep 3; adb wait-for-device
# A system dialog would take the focus from the app.
adb shell settings put global hide_error_dialogs 1
adb uninstall "$app" > /dev/null 2>&1 || :
adb install "$old" > /dev/null || fail "the previous version does not install"
start 'the previous version'
owner=$(adb shell stat -c %u:%g "$data" | tr -d '\r')
adb shell "echo kept > $data/upgrade-test && chown $owner $data/upgrade-test"
adb shell am force-stop "$app"
adb logcat -b crash -c

adb install -r "$new" > /dev/null || fail "the new version does not install over the previous one"
now=$(adb shell dumpsys package "$app" | sed -n 's/.*versionName=//p' | head -1 | tr -d '\r')
test "$now" = "$version" || fail "expected $version, got $now"
start 'the new version'
test "$(adb shell cat "$data/upgrade-test" | tr -d '\r')" = kept || fail 'the data did not survive'
crashes=$(adb logcat -b crash -d)
case $crashes in *"$app"*) fail 'crash after the upgrade' ;; esac
echo "Android: $version installed over the previous version, data kept, app running."
