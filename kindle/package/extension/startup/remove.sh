#!/bin/sh
# Leaves the Kindle to its usual interface: takes back all that install.sh put.

job=/etc/upstart/bathynomos-paper.conf

give_up() {
  eips 2 2 "$1"
  exit 1
}

if [ -e "$job" ] || [ -e "$job.new" ]; then
  trap 'exit 1' HUP INT TERM
  trap 'sync; mntroot ro' EXIT
  if ! mntroot rw || ! rm -f "$job" "$job.new"; then
    give_up "The system of the Kindle cannot be changed."
  fi
  trap - EXIT
  sync
  mntroot ro || give_up "Paper is removed. Restart the Kindle now."
fi
rm -rf /var/local/bathynomos-paper /var/local/bathynomos-paper.new \
  /var/local/bathynomos-paper-starts
eips 2 2 "Paper no longer opens by itself."
