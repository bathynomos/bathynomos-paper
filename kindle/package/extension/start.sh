#!/bin/sh
# Gives the screen to BathynomOS Paper, and then back to the system of the Kindle.
# Usage: start.sh [<drive of the books> <directory to empty once Paper answers>]

running=/var/tmp/bathynomos-paper
stopped=$running/stopped
fetched=/var/local/bathynomos-paper-fetched
# The version that was fetched last runs in place of the one that was copied, and the one
# before is kept beside it.
newest=$fetched/paper
before=$fetched/paper-before
# It has `new` until that version starts, then `started` until it has answered the reader,
# with a line for each time that it was left properly before that.
trial=$newest/trial
most_left=5
# In KB, for a copy of the programs: twice what they take, for the system to go on.
room=65536
# What Paper ends with once it has fetched a version.
again=75
# What it ends with once a computer wants the drive.
wanted=76
# Without tmd, the storage of a Kindle was reported to fill up within days (KOReader issue
# 16630): it stays.
services="stored webreader kfxreader kfxview todo rcm archive scanner otav3 otaupd"

# A computer has the drive for itself: this script goes on from elsewhere.
if [ "$0" != "$running/start.sh" ]; then
  # It takes a moment to come: a second touch on it does nothing. What a run that was
  # cut short has left there does not count.
  if ! mkdir "$running" 2> /dev/null; then
    pidof bathynomos-paper-kindle > /dev/null && exit 0
    grep -q start.sh "/proc/$(cat "$running/pid")/cmdline" 2> /dev/null && exit 0
    # That run may have left them frozen, and they are asked things.
    killall -CONT awesome volumd
  fi
  echo $$ > "$running/pid"
  touch "$stopped"
  copied=$(cd "$(dirname "$0")" && pwd)
  cp "$0" "$running/start.sh" || exit
  cd / || exit
  exec sh "$running/start.sh" "${1:-${copied%/extensions/*}}" "$2" "$copied" \
    < /dev/null > /dev/null 2>&1
fi
storage=$1
starts=$2
# The package that a computer copied. This script is always its own.
copied=$3
extension=$storage/extensions/bathynomos-paper
# Where the package goes to open as the Kindle starts, and what has it do so.
installed=/var/local/bathynomos-paper
job=/etc/upstart/bathynomos-paper.conf

# At once: a version of which only a part is left would still be run.
drop() {
  rm -rf "$fetched/gone"
  [ ! -e "$1" ] || mv "$1" "$fetched/gone"
  rm -rf "$fetched/gone"
}
# Has the package that was copied run, from elsewhere if it is on the drive.
take_out() {
  programs=$copied
  case $copied in
    "$storage"/*) ;;
    *)
      rm -rf "$fetched/copied"
      return
      ;;
  esac
  set -- bathynomos-paper-kindle bathynomos-reader-pdf certificates.pem run.sh version
  mkdir -p "$fetched/copied"
  # Their sizes and their times: the drive takes seconds to read them all.
  told=$(cd "$copied" && stat -c '%n %s %Y' "$@")
  if [ -z "$told" ] || [ "$told" != "$(cat "$fetched/copied/told")" ]; then
    rm "$fetched/copied"/*
    # Without room for them, the drive stays with Paper.
    left=$(df -kP /var/local | tail -n 1 | tr -s ' ' | cut -d ' ' -f 4)
    if [ -z "$told" ] || ! [ "$left" -ge "$room" ] \
      || ! (cd "$copied" && cp "$@" "$fetched/copied") || ! sync; then
      rm -rf "$fetched/copied"
      echo "No room for a copy of the programs: a computer cannot have the drive." \
        >> "$extension/log.txt"
      return
    fi
    echo "$told" > "$fetched/copied/told"
  fi
  programs=$fetched/copied
}
# Finds the programs to run. A version that has not answered the reader is left for the one
# before, and its number is kept to tell them. `on_trial` is empty but for a version that is
# run for the first time.
settle() {
  if [ -e "$trial/started" ]; then
    cp "$newest/version" "$fetched/failed"
    drop "$newest"
  fi
  # That, or the power went while a version took its place.
  [ -e "$newest" ] || [ ! -e "$before" ] || mv "$before" "$newest"
  on_trial=
  # What was fetched is for the package that it was put over: another one is what the reader
  # wants. A version that failed is still there if nothing can be written.
  if cmp -s "$newest/over" "$copied/version" && [ ! -e "$trial/started" ]; then
    programs=$newest
    rm -rf "$fetched/copied"
    [ ! -e "$trial/new" ] || ! mv "$trial/new" "$trial/started" || on_trial=$trial
  else
    take_out
  fi
  sync
}
# A version that was left properly may only not have been touched: it is tried again, but
# not for ever, in case that is all it does.
forgive() {
  [ -e "$trial/started" ] || return 0
  echo >> "$trial/started"
  [ "$(wc -l < "$trial/started")" -ge "$most_left" ] || mv "$trial/started" "$trial/new"
  sync
}

# The language of the reader.
if [ -r /var/local/system/locale ]; then
  . /var/local/system/locale
  export LANG
fi

is_turning_off() {
  initctl status shutdown | grep -q start/
}
has_interface() {
  initctl status x | grep -q start/running && initctl status framework | grep -q start/running
}
# Those that have windows come back with the interface when it is gone: one that starts
# without it fails, and the Kindle restarts after a few failures.
can_start() {
  case $1 in
    stored | webreader | kfxreader | kfxview | scanner) has_interface ;;
  esac
}
# Paper ends the programs that it fetched, unless it was cut short.
end_fetched() {
  # One command for all: there are more than a hundred programs.
  # shellcheck disable=SC2012 # The names are numbers.
  ls -l /proc/[0-9]*/exe | sed -n "s|.* /proc/\([0-9]*\)/exe -> $fetched/.*|\1|p" \
    | while read -r program; do
      kill -KILL "$program"
    done
}
# The interface of the system cannot end a Wi-Fi that is kept off, but it can end the airplane
# mode.
free_wifi() {
  if lipc-hash-prop -n com.lab126.cmd disableInterfaces | grep -q 'wifi = (1)'; then
    lipc-set-prop com.lab126.cmd wirelessEnable 0
    echo '{ wifi = (0) }' | lipc-hash-prop com.lab126.cmd disableInterfaces > /dev/null
  fi
}
# The usual interface may wait for the end of this, which waits for nothing in turn.
give_back() {
  trap '' HUP INT TERM
  trap - EXIT
  ! is_turning_off || forgive
  end_fetched
  killall -CONT awesome volumd
  free_wifi &
  while read -r service; do
    is_turning_off && break
    can_start "$service" && initctl start --no-wait "$service"
  done < "$stopped"
  # As the home button of the Kindles that have one.
  is_turning_off || ! has_interface || lipc-set-prop com.lab126.appmgrd startdefault 0
  rm -rf "$running"
}
trap give_back EXIT
trap 'exit 1' HUP INT TERM

# It would give the drive to a computer while the books are read: Paper lets go of them
# first.
has_drive=$(lipc-get-prop com.lab126.volumd driveModeState)
killall -STOP volumd
# The menu that started this has closed.
sleep 1
# The window manager turns the picture when the Kindle is held upside down, but not what the
# finger and the buttons tell.
PAPER_HELD=$(lipc-get-prop com.lab126.winmgr orientation)
export PAPER_HELD
# It would put other windows above Paper.
killall -STOP awesome
for service in $services; do
  stop "$service" && echo "$service" >> "$stopped"
done

# The Wi-Fi would ask Amazon for a page after each connection, and leave the network
# without an answer.
if [ ! -e "$storage/WIFI_NO_NET_PROBE" ]; then
  touch "$storage/WIFI_NO_NET_PROBE" && restart wifid
  # It takes a moment to answer, and Paper then follows it.
  tries=0
  until lipc-get-prop com.lab126.wifid cmState > /dev/null || [ "$tries" -ge 10 ]; do
    tries=$((tries + 1))
    sleep 1
  done
fi

# `run <what this version does of the cable> <where it writes>`
run() {
  # What a run that was cut short has left would stand in the way.
  end_fetched
  PAPER_CABLE=$1 "$programs/run.sh" --kept "$extension/kept" --package "$copied" \
    --programs "$fetched" ${starts:+--starts "$starts"} ${on_trial:+--starts "$on_trial"} \
    "$storage/books" 2>> "$2"
}

mkdir -p "$extension/kept"
: > "$extension/log.txt"
# The reader told Paper to open no more as the Kindle starts, while it ran from there.
[ -e "$job" ] || [ "$copied" = "$installed" ] || rm -rf "$installed" "$installed-starts"
while :; do
  # A computer may have removed anything while it had the drive.
  [ -e "$copied/start.sh" ] || exit 1
  mkdir -p "$storage/books" "$extension/kept"
  settle
  cable=followed
  # The system has another way with computers.
  [ "$has_drive" = 0 ] || cable=
  # The code of the reader is only asked by the interface of the maker, before it gives the
  # drive.
  [ ! -e /var/local/system/userpasswdenabled ] || cable=
  [ "$programs" != "$copied" ] || [ "${copied#"$storage"/}" = "$copied" ] || cable=
  run "$cable" "$extension/log.txt"
  status=$?
  if [ "$status" -eq "$wanted" ]; then
    forgive
    # Paper has ended, and nothing of it is on the drive. What tells the reader meanwhile
    # has the system give the drive, and ends once it is back.
    run given "$running/log.txt"
    status=$?
    cat "$running/log.txt" >> "$extension/log.txt"
    rm "$running/log.txt"
    [ "$status" -eq 0 ] || exit "$status"
    continue
  fi
  if [ "$status" -eq 0 ] || is_turning_off; then
    forgive
    exit "$status"
  fi
  # The one before takes the place of a version that fails before it answers.
  [ "$status" -eq "$again" ] || [ -n "$on_trial" ] || exit "$status"
done
