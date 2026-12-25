#!/usr/bin/env bash
# The phone's app on an emulator of its own, without a window or sound: builds,
# installs, presses and looks. Everything goes to that emulator alone
# (ANDROID_SERIAL below), never to a phone that is plugged in or to another
# project's.
#
#   scripts/android.sh emulator       starts it, and makes it the first time;
#                                     CODE=FILE has its camera see that picture
#   scripts/android.sh build [ABI]    .nsh/out/618code.apk of this worktree, for x86_64,
#                                     the emulator's, or arm64-v8a, a phone's
#   scripts/android.sh install        what was built last, over what is there
#   scripts/android.sh start          the app, as its launcher does
#   scripts/android.sh shot FILE      a screenshot, as PNG
#   scripts/android.sh tap X Y        in pixels of the screenshot (1080x2400)
#   scripts/android.sh type TEXT      types into what has the keyboard
#   scripts/android.sh back
#   scripts/android.sh link URL       opens a link of the app's (code618:...)
#   scripts/android.sh log [ARGS]     what the app logged, and why it crashed;
#                                     -f goes on
#   scripts/android.sh adb ...        anything else, to this emulator
#   scripts/android.sh stop           ends the emulator
#
# Needs the Android SDK with system-images;android-35;google_apis;x86_64, a JDK,
# and nsh to build. Both APKs are signed with ~/.android/debug.keystore, so that one
# installs over another that was built on the same computer.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
app=com.code618.app
avd=phone618
port=5580
export ANDROID_SERIAL=emulator-$port
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export JAVA_HOME=${JAVA_HOME:-$HOME/Android/jdk-21}
export PATH=$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$ANDROID_HOME/cmdline-tools/latest/bin:$PATH

runs() { adb devices | grep -q "^$ANDROID_SERIAL"; }

make_avd() {
  echo no | avdmanager create avd --name $avd --device pixel_7 \
    --package 'system-images;android-35;google_apis;x86_64' >/dev/null
  local config=${ANDROID_AVD_HOME:-$HOME/.android/avd}/$avd.avd/config.ini
  sed -i -E '/^(hw.ramSize|hw.keyboard|hw.camera.back|disk.dataPartition.size) *=/d' "$config"
  printf '%s\n' hw.ramSize=2G hw.keyboard=yes hw.camera.back=emulated disk.dataPartition.size=6G >>"$config"
}

case "${1:-}" in
emulator)
  runs && { echo "it runs already"; exit; }
  emulator -list-avds | grep -qx $avd || make_avd
  camera=emulated
  [ -z "${CODE:-}" ] || camera=imagefile:$(realpath "$CODE")
  log=${TMPDIR:-/tmp}/618code-emulator.log
  setsid nohup emulator -avd $avd -port $port -no-window -no-audio -no-boot-anim -no-snapshot \
    -gpu swiftshader_indirect -camera-back "$camera" >"$log" 2>&1 </dev/null &
  timeout 240 adb wait-for-device shell 'while [ "$(getprop sys.boot_completed)" != 1 ]; do sleep 1; done
    # Slow as it is, it would ask whether to wait for its own bars.
    settings put global hide_error_dialogs 1
    until dumpsys window | grep "mCurrentFocus.*Launcher" >/dev/null; do sleep 1; done' ||
    { tail "$log"; exit 1; }
  adb shell settings put global window_animation_scale 0
  ;;
build)
  cd "$root" && nsh package --target android --abi "${2:-x86_64}"
  ;;
install) adb install -r "$root/.nsh/out/618code.apk" ;;
start)
  adb shell monkey -p $app -c android.intent.category.LAUNCHER 1 2>&1 | grep -q 'injected: 1' ||
    { echo "it did not start: is it installed?" >&2; exit 1; }
  ;;
shot) adb exec-out screencap -p >"$2" ;;
tap) adb shell input tap "$2" "$3" ;;
type) adb shell input text "$(printf %q "${2// /%s}")" ;;
back) adb shell input keyevent BACK ;;
link) adb shell am start -W -a android.intent.action.VIEW -d "$(printf %q "$2")" $app >/dev/null ;;
log)
  shift
  [ "${1:-}" = -f ] && shift || set -- -d "$@"
  adb logcat "$@" -s nsh AndroidRuntime:E DEBUG:F libc:F
  ;;
adb) shift; adb "$@" ;;
stop)
  # Or what was installed last is lost.
  adb shell sync
  adb emu kill
  ;;
*) sed -n '2,/^set /{/^#/p}' "$0"; exit 2 ;;
esac
