#!/bin/sh
# Installs 618code for this user from the newest GitHub Release, without root:
#
#   curl -fsSL https://raw.githubusercontent.com/re-ton618/618code/main/scripts/install-linux.sh | sh
#
# Puts the app in ~/.local/opt/618code, links ~/.local/bin/618code, which is its
# command too (`618code --help`), and adds its launcher entry, its icon and its
# code618:// links. Once installed, the app updates itself.
#
#   VERSION=0.1.0 sh install-linux.sh    a given release
#   BASE_URL=URL sh install-linux.sh     from another place, which has a
#                                        release's archive and SHA256SUMS.txt
#   sh install-linux.sh --uninstall      removes the app, and keeps its data in
#                                        ~/.local/share/com.code618.app

set -eu

name="618code"
id="com.code618.app"
releases="https://github.com/re-ton618/618code/releases"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
opt="$HOME/.local/opt"
bin="$HOME/.local/bin"
app="$opt/$name"
entry="$data/applications/$id.desktop"
icon="$data/icons/hicolor/256x256/apps/$id.png"
metainfo="$data/metainfo/$id.metainfo.xml"

say() { printf '%s\n' "$*"; }
fail() { printf 'error: %s\n' "$*" >&2; exit 1; }

refresh() {
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q "$data/applications" 2>/dev/null || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t "$data/icons/hicolor" 2>/dev/null || true
  fi
}

# One that runs reads from its folder, and its agents work in it: it is not
# taken away under them.
not_running() {
  [ -e "$app/$name" ] || return 0
  program=$(readlink -f "$app/$name")
  for running in /proc/[0-9]*/exe; do
    if [ "$(readlink "$running" 2>/dev/null)" = "$program" ]; then
      fail "618code is running: quit it (File > Quit), then run this again"
    fi
  done
}

case "${1:-}" in
  "") ;;
  --uninstall)
    not_running
    rm -rf "$app"
    rm -f "$bin/$name" "$entry" "$icon" "$metainfo"
    refresh
    say "618code is removed. Its data is still in $data/$id."
    exit 0
    ;;
  *) fail "it takes --uninstall or nothing" ;;
esac

[ "$(uname -s)" = Linux ] || fail "this installs the Linux app"
[ "$(uname -m)" = x86_64 ] || fail "there are releases for x86_64 only, not for $(uname -m)"
for tool in curl tar gzip sha256sum; do
  command -v "$tool" >/dev/null 2>&1 || fail "$tool is needed"
done
not_running

if [ -n "${BASE_URL:-}" ]; then
  from="${BASE_URL%/}"
elif [ -n "${VERSION:-}" ]; then
  from="$releases/download/v${VERSION#v}"
else
  from="$releases/latest/download"
fi

# Beside the app's folder, so that putting it in place is a rename.
mkdir -p "$opt"
work=$(mktemp -d "$opt/.$name-XXXXXX")
trap 'rm -rf "$work"' EXIT
trap 'exit 1' INT TERM

# The sums name the archives, and so the version. The smaller one, where this
# system can read it.
curl -fsSL -o "$work/sums" "$from/SHA256SUMS.txt" || fail "there is no release at $from"
pack=gz
if command -v xz >/dev/null 2>&1; then pack=xz; fi
grep "  $name-[^ ]*-linux-x86_64\.tar\.$pack\$" "$work/sums" >"$work/sum" ||
  fail "the release at $from has no Linux archive"
archive=$(sed 's/^[^ ]*  //' "$work/sum")
version=${archive#"$name"-}
version=${version%-linux-x86_64.*}

say "Downloading 618code $version"
curl -fL --progress-bar -o "$work/$archive" "$from/$archive" || fail "could not download $from/$archive"
(cd "$work" && sha256sum -c sum >/dev/null 2>&1) || fail "$archive is not what the release says it is"
case "$pack" in
  xz) xz -dc "$work/$archive" ;;
  gz) gzip -dc "$work/$archive" ;;
esac | tar -xf - -C "$work"

# Whether all it links is here is for the system to say.
if ! LD_BIND_NOW=1 "$work/$name/$name" --help >/dev/null 2>"$work/trouble"; then
  cat "$work/trouble" >&2
  say "618code does not start here. It needs GTK 4.14 or newer and glibc 2.39 or newer."
  # shellcheck source=/dev/null
  ID='' ID_LIKE='' && [ -r /etc/os-release ] && . /etc/os-release
  case " $ID $ID_LIKE " in
    *" arch "*) say "To install GTK: sudo pacman -S --needed gtk4" ;;
    *" debian "* | *" ubuntu "*) say "To install GTK: sudo apt install libgtk-4-1" ;;
    *" fedora "* | *" rhel "*) say "To install GTK: sudo dnf install gtk4" ;;
    *" suse "* | *" opensuse "*) say "To install GTK: sudo zypper install libgtk-4-1" ;;
  esac
  exit 1
fi

# Replaced whole: nothing of an older version stays beside the new one. Nor is it
# left halfway, with the old one in the folder that goes at the end.
not_running
trap '' INT TERM
if [ -e "$app" ]; then mv "$app" "$work/old"; fi
if ! mv "$work/$name" "$app"; then
  if [ -e "$work/old" ]; then mv "$work/old" "$app"; fi
  fail "could not write $app"
fi

mkdir -p "$bin" "$data/applications" "$(dirname "$icon")" "$(dirname "$metainfo")"
ln -sf "$app/$name" "$bin/$name"
cp "$app/$id.png" "$icon"
cp "$app/$id.metainfo.xml" "$metainfo"
# By its full path, as a launcher's PATH may lack ~/.local/bin. The entry has the
# scheme of its links already.
sed "s|^Exec=.*|Exec=\"$app/$name\" %u|" "$app/$id.desktop" >"$entry"
refresh

say "618code $version is installed: open it from your launcher, or run $name."
case ":$PATH:" in
  *":$bin:"*) ;;
  *) say "To run $name from a terminal, add $bin to your PATH." ;;
esac
if ! command -v omp >/dev/null 2>&1 && ! command -v pi >/dev/null 2>&1; then
  say "It drives OMP (https://omp.sh) or Pi (https://pi.dev): install one of them too."
fi
