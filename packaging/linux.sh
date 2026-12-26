#!/usr/bin/env bash
# Makes the .deb and the .rpm of a release from the .deb that `nsh package`
# wrote. nsh's own ask for WebKitGTK, which the app does not link, and its .rpm
# names packages that openSUSE calls otherwise.
#
#   packaging/linux.sh FILE.deb FOLDER    writes both into FOLDER
#
# Needs dpkg-deb and rpmbuild.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
made=$(realpath "$1")
to=$(realpath "$2")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

dpkg-deb --raw-extract "$made" "$work/deb"
version=$(dpkg-deb --field "$made" Version)

# GTK brings Pango, Cairo and the rest. The app is built on Ubuntu 24.04, so it
# needs that glibc.
sed -i 's/^Depends: .*/Depends: libc6 (>= 2.39), libgtk-4-1 (>= 4.14)/' "$work/deb/DEBIAN/control"
dpkg-deb --root-owner-group --build "$work/deb" "$to/618code-$version-linux-amd64.deb"

rm -r "$work/deb/DEBIAN"
rpmbuild -bb "$here/618code.spec" --quiet \
  --define "_topdir $work/rpm" --define "app_version $version" --define "tree $work/deb"
cp "$work"/rpm/RPMS/x86_64/*.rpm "$to/618code-$version-linux-x86_64.rpm"
