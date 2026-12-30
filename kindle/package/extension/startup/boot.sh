#!/bin/sh
# Opens BathynomOS Paper as the Kindle starts. Its usual interface waits for the end of
# this, whatever its end is: nothing here waits for something without a limit but Paper.

programs=$(cd "$(dirname "$0")/.." && pwd)
storage=/mnt/us
# One empty file for each start since Paper last answered the reader: nothing in them can
# be cut short with the power. Paper removes them.
starts=/var/local/bathynomos-paper-starts
most_failed=2
# The Kindle was turned off properly, and Paper may never have been touched.
most_turned_off=5

# The usual interface may start again: Paper opens once each time the Kindle does, which
# empties this directory.
mkdir /var/tmp/bathynomos-paper-started 2> /dev/null || exit 0

# The Kindle remembers a Wi-Fi that Paper keeps off, even if the power goes, and its usual
# interface cannot turn it on: `start.sh` does the same when Paper is left.
free_wifi() {
  if lipc-hash-prop -n com.lab126.cmd disableInterfaces | grep -q 'wifi = (1)'; then
    lipc-set-prop com.lab126.cmd wirelessEnable 0
    echo '{ wifi = (0) }' | lipc-hash-prop com.lab126.cmd disableInterfaces > /dev/null
  fi
}
leave() {
  free_wifi &
  exit 0
}

start=
paper=
is_stopping=
# With all that it has started, which is a group of its own once `setsid` runs.
end_paper() { kill -TERM "-$paper" || kill "$paper"; }
stop() {
  is_stopping=yes
  [ -e "$start" ] && mv "$start" "$starts/turned-off.$turned_off"
  if initctl status shutdown | grep -q start/; then
    # The usual interface would start in place of Paper, which ends with the windows.
    initctl stop --no-wait lab126_gui
  elif [ -n "$paper" ]; then
    end_paper
  fi
}
trap stop TERM
# The windows may stay if Paper does.
finish() {
  waited=0
  while kill -0 "$paper"; do
    [ "$waited" -ne 20 ] || end_paper
    sleep 1
    waited=$((waited + 1))
  done
  exit 0
}

# The drive has the books, and the wish of the reader to do without Paper.
waited=0
until grep -q " $storage " /proc/mounts; do
  [ -z "$is_stopping" ] || exit 0
  [ "$waited" -lt 10 ] || leave
  sleep 1
  waited=$((waited + 1))
done
for wish in "$storage"/paper-off*; do
  [ -e "$wish" ] && leave
done
# Only the usual interface asks for the code of the reader.
[ -e /var/local/system/userpasswdenabled ] && leave

mkdir -p "$starts"
# How many there are of this kind, in `count`.
count() {
  set -- "$starts/$1".*
  count=$#
  [ -e "$1" ] || count=0
}

while [ -z "$is_stopping" ]; do
  count turned-off
  turned_off=$count
  count failed
  if [ "$count" -ge "$most_failed" ] || [ "$turned_off" -ge "$most_turned_off" ]; then
    leave
  fi
  # It failed, until something better is known.
  start=$starts/failed.$count
  : > "$start" || exit 1
  sync
  if [ -n "$is_stopping" ]; then
    stop
    exit 0
  fi

  # Out of the reach of Upstart, which ends all that this has started.
  setsid "$programs/start.sh" "$storage" "$starts" &
  paper=$!
  # The signal came before there was something to end.
  [ -z "$is_stopping" ] || stop
  wait "$paper"
  status=$?
  # The signal ended the wait, and not Paper.
  [ -z "$is_stopping" ] || finish
  # The reader left.
  [ "$status" -eq 0 ] && exit 0
  # It opens again only if it had answered the reader before it failed.
  [ -e "$start" ] && exit 1
  # A computer had the drive, and it did not come back.
  grep -q " $storage " /proc/mounts || exit 1
done
