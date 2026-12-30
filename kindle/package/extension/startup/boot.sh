#!/bin/sh
# Opens BathynomOS Paper as the Kindle starts, and leaves its usual interface alone when
# it is asked to, or when the last starts were no good.

programs=$(cd "$(dirname "$0")/.." && pwd)
storage=/mnt/us
# One empty file for each start since Paper last answered the reader: nothing in them can
# be cut short with the power. Paper removes them.
starts=/var/local/bathynomos-paper-starts
most_failed=2
# The Kindle was turned off properly, and Paper may never have been touched.
most_turned_off=5

# The interface of the maker may start again: Paper opens once each time the Kindle does,
# which empties this directory.
mkdir /var/tmp/bathynomos-paper-started 2> /dev/null || exit 0

has_home() {
  [ -n "$(lipc-get-prop com.lab126.appmgrd activeApp)" ]
}
# The usual interface has its home, and the drive has the books and the wish of the reader
# to do without Paper.
waited=0
until has_home && grep -q " $storage " /proc/mounts; do
  [ "$waited" -lt 180 ] || exit 0
  sleep 1
  waited=$((waited + 1))
done
for wish in "$storage"/paper-off*; do
  [ -e "$wish" ] && exit 0
done
# Only the usual interface asks for the code of the reader.
[ -e /var/local/system/userpasswdenabled ] && exit 0
# The reader was faster, and opened it.
[ -e /var/tmp/bathynomos-paper ] && exit 0

mkdir -p "$starts"
# How many there are of this kind, in `count`.
count() {
  set -- "$starts/$1".*
  count=$#
  [ -e "$1" ] || count=0
}

start=
is_stopping=
stop() {
  is_stopping=yes
  [ -e "$start" ] && mv "$start" "$starts/turned-off.$turned_off"
}
trap stop TERM

while [ -z "$is_stopping" ]; do
  count turned-off
  turned_off=$count
  count failed
  if [ "$count" -ge "$most_failed" ] || [ "$turned_off" -ge "$most_turned_off" ]; then
    exit 0
  fi
  # It failed, until something better is known.
  start=$starts/failed.$count
  : > "$start" || exit 1
  sync
  if [ -n "$is_stopping" ]; then
    stop
    exit 0
  fi

  "$programs/start.sh" "$storage" "$starts" &
  paper=$!
  wait "$paper"
  status=$?
  if [ -n "$is_stopping" ]; then
    # The signal ended the wait, and not Paper.
    wait "$paper"
    exit 0
  fi
  # The reader left.
  [ "$status" -eq 0 ] && exit 0
  # It opens again only if it had answered the reader before it failed.
  [ -e "$start" ] && exit 1
  # A computer had the drive, and it did not come back.
  grep -q " $storage " /proc/mounts || exit 1
done
