#!/usr/bin/env bash
# Builds what nsh.json's `android.libraries` has the APK take in, both of them
# kept in the repository: `nsh package` runs this for nobody. Run it after
# changing what is in android/java or android/sounds.
#
#   android/phone.jar    the app's own Java, with the part of ZXing that reads
#                        QR codes (github.com/zxing/zxing, Apache License 2.0:
#                        LICENSE-ZXING)
#   android/sounds.aar   the sounds of its notifications, as Android's resources
#
# Needs JAVA_HOME and ANDROID_HOME with platforms;android-35 (`wt android` sets
# both).
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
build=$(mktemp -d)
trap 'rm -rf "$build"' EXIT
java=${JAVA_HOME:?set JAVA_HOME to a JDK}/bin
platform=${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}/platforms/android-35/android.jar
zxing=https://repo1.maven.org/maven2/com/google/zxing/core/3.5.4/core-3.5.4.jar
zxing_sum=71de5d89341b5fcf5dd89da7f44e84d825d0e084cdf3ec77c9abe26b0f0ceb13
# The same content makes the same file.
pack() { "$java/jar" --create --no-manifest --date=2026-01-01T00:00:00Z --file "$@"; }

kept=${XDG_CACHE_HOME:-$HOME/.cache}/618code/$zxing_sum.jar
if [ ! -f "$kept" ]; then
  mkdir -p "$(dirname "$kept")"
  curl -sSfL "$zxing" -o "$build/zxing.jar"
  echo "$zxing_sum  $build/zxing.jar" | sha256sum --check --quiet
  mv "$build/zxing.jar" "$kept"
fi

mkdir -p "$build/classes" "$build/zxing" "$build/aar/res/raw"
find "$here/java" -name '*.java' | sort >"$build/sources"
"$java/javac" --release 11 -Xlint:all,-options -classpath "$platform:$kept" \
  -d "$build/classes" @"$build/sources"
(cd "$build/zxing" && "$java/jar" --extract --file "$kept")
for part in '*.class' 'common/*.class' 'common/detector/*.class' 'common/reedsolomon/*.class' \
  'qrcode/QRCodeReader.class' 'qrcode/decoder/*.class' 'qrcode/detector/*.class'; do
  (cd "$build/zxing" && cp --parents com/google/zxing/$part "$build/classes")
done
# Of the formats it does not read.
rm "$build"/classes/com/google/zxing/Multi*.class
pack "$here/phone.jar" -C "$build/classes" .

mkdir "$build/none"
pack "$build/aar/classes.jar" -C "$build/none" .
cat >"$build/aar/AndroidManifest.xml" <<'XML'
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.code618.sounds" />
XML
cp "$here"/sounds/* "$build/aar/res/raw/"
# Which of them its code uses: it has none.
: >"$build/aar/R.txt"
pack "$here/sounds.aar" -C "$build/aar" .
ls -l "$here/phone.jar" "$here/sounds.aar"
