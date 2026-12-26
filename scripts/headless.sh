#!/usr/bin/env bash
# Runs the app in a compositor without a screen, for screenshots: nothing
# opens on the desktop, and the app's settings go to a throwaway folder. It
# has no session bus, or its file dialogs would open on the desktop. The
# agents it runs are real, and so are the folders they are given. A message
# gets to one only with the model for tests or a stand-in (scripts/agent.py).
#
# BUS=address gives it a session bus of your own, for the tray: one without
# service folders, or what it asks for is started on the desktop.
#
#   scripts/headless.sh start [WxH]    builds, then starts the compositor and
#                                      the app in it (1280x800 without a size)
#   scripts/headless.sh shot FILE      a screenshot of all of it, as PNG
#   scripts/headless.sh key ctrl+shift+t   presses a key with what is held
#                                      (letters, enter, tab, escape, left…)
#   scripts/headless.sh hold ctrl+shift+d MS   the same, held for that long
#   scripts/headless.sh type TEXT      types into what has the keyboard
#   scripts/headless.sh click X Y [right]
#   scripts/headless.sh drag X1 Y1 X2 Y2
#   scripts/headless.sh wheel X Y LINES      down, or up for less than 0
#   scripts/headless.sh hover X Y
#   scripts/headless.sh msg ...        anything else, as swaymsg takes it
#   scripts/headless.sh restart        the app again, with what it kept
#   scripts/headless.sh again          starts it a second time beside the first
#   scripts/headless.sh ask ...        asks it something, as the 618code command
#   scripts/headless.sh stop
#
# Needs sway, grim, xkbcli and python3. Several may run at once, each with a RUN of its
# own: RUN=chat scripts/headless.sh start.
# BINARY=/path runs that binary, such as a packaged one, and builds none.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
dir="${TMPDIR:-/tmp}/618code-headless-${RUN:-main}"
binary=${BINARY:-$root/target/${PROFILE:-debug}/618code}

session() { # shellcheck disable=SC1091
  source "$dir/session"
}

app() {
  start "$dir/app.log" &
  echo $! >"$dir/app.pid"
}

agent() { # NAME VARIABLE: what the app is to run for it, kept to the model for tests
  local homes=$HOME/.local/share/tern/omp/bin:$HOME/.local/bin:$HOME/.pi/agent/bin:$HOME/.bun/bin:$HOME/.omp/bin
  local real=${!2:-$(PATH=$PATH:$homes command -v "$1")}
  # Of one that is not there the app has to tell.
  [ -x "$real" ] || { echo "${real:-/nonexistent/$1}"; return; }
  mkdir -p "$dir/bin"
  printf '#!/bin/bash\nexec %q %q %q "$@"\n' "$root/scripts/agent.py" "$1" "$real" >"$dir/bin/$1"
  chmod +x "$dir/bin/$1"
  echo "$dir/bin/$1"
}

start() { # LOG: the app, in a process group of its own
  session
  OMP_BIN=$(agent omp OMP_BIN) PI_BIN=$(agent pi PI_BIN)
  export OMP_BIN PI_BIN
  WAYLAND_DISPLAY=$WAYLAND_DISPLAY SWAYSOCK=$SWAYSOCK GDK_BACKEND=wayland \
    XDG_CONFIG_HOME="$dir/config" XDG_DATA_HOME="$dir/data" \
    XDG_CACHE_HOME="$dir/cache" XDG_STATE_HOME="$dir/state" DISPLAY='' \
    GSETTINGS_BACKEND=memory DBUS_SESSION_BUS_ADDRESS="${BUS:-unix:path=/nonexistent}" \
    exec setsid "$binary" >"$1" 2>&1
}

input() { # commands of scripts/input.py
  printf '%s\n' "$@" >"$dir/input"
  sleep 0.3
}

end() { # the process group of a pid file, waited for: an app saves as it goes
  [ -f "$dir/$1.pid" ] || return 0
  local group
  group=$(cat "$dir/$1.pid")
  kill -- "-$group" 2>/dev/null || true
  for _ in $(seq 50); do kill -0 -- "-$group" 2>/dev/null || break; sleep 0.05; done
  rm -f "$dir/$1.pid"
}

case "${1:-}" in
  start)
    size=${2:-1280x800}
    [ -n "${BINARY:-}" ] || (cd "$root" && cargo build ${PROFILE:+--profile "$PROFILE"})
    end app; end input; end sway
    rm -rf "$dir"
    mkdir -p "$dir"/{config,data,cache,state}
    cat >"$dir/sway.conf" <<CONF
output HEADLESS-1 resolution $size position 0 0
default_border none
default_floating_border none
focus_on_window_activation focus
seat * hide_cursor 0
exec sh -c 'printf "WAYLAND_DISPLAY=%s\nSWAYSOCK=%s\n" "\$WAYLAND_DISPLAY" "\$SWAYSOCK" >$dir/session'
CONF
    WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
      WAYLAND_DISPLAY='' DISPLAY='' setsid sway -c "$dir/sway.conf" >"$dir/sway.log" 2>&1 &
    echo $! >"$dir/sway.pid"
    for _ in $(seq 50); do [ -s "$dir/session" ] && break; sleep 0.1; done
    session
    mkfifo "$dir/input"
    WAYLAND_DISPLAY=$WAYLAND_DISPLAY setsid python3 "$root/scripts/input.py" \
      "${size%x*}" "${size#*x}" <>"$dir/input" >"$dir/input.log" 2>&1 &
    echo $! >"$dir/input.pid"
    app
    sleep "${WAIT:-2}"
    ;;
  restart) end app; app; sleep "${WAIT:-2}" ;;
  again) (start "$dir/again.log") ;;
  ask) shift; XDG_DATA_HOME="$dir/data" exec "$binary" "$@" ;;
  stop) end app; end input; end sway ;;
  shot) session; WAYLAND_DISPLAY=$WAYLAND_DISPLAY grim "$2" ;;
  key) input "key $2" ;;
  hold) input "hold $2 $3"; sleep "$(($3 / 1000 + 1))" ;;
  type) input "type $2" ;;
  hover) input "move $2 $3" ;;
  click) input "move $2 $3" "sleep 60" "down ${4:-}" "sleep 40" "up ${4:-}" ;;
  wheel) input "move $2 $3" "wheel $4" ;;
  drag)
    steps=("move $2 $3" "sleep 60" "down" "sleep 120")
    for step in $(seq 1 20); do
      steps+=("move $(($2 + ($4 - $2) * step / 20)) $(($3 + ($5 - $3) * step / 20))")
    done
    input "${steps[@]}" "sleep 150" "up"
    sleep 0.8
    ;;
  msg) session; shift; swaymsg -s "$SWAYSOCK" -- "$@" ;;
  *) sed -n '2,30p' "$0"; exit 2 ;;
esac
