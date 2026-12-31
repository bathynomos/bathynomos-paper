#!/bin/sh
# Leaves the Kindle to its usual interface: takes back all that install.sh put. With
# `PAPER_OPEN`, Paper has the screen and may run from those programs: they stay, and start.sh
# removes them the next time.

job=/etc/upstart/bathynomos-paper.conf

say() {
  echo "$1"
  [ -n "$PAPER_OPEN" ] || eips 2 2 "$1"
}
give_up() {
  say "$1"
  exit 1
}

# The system is never left open, whatever ends this.
close() {
  trap '' HUP INT TERM
  trap - EXIT
  rm -f "$job.new"
  sync
  mntroot ro
}

if [ -e "$job" ] || [ -e "$job.new" ]; then
  trap 'exit 1' HUP INT TERM
  trap close EXIT
  if ! mntroot rw || ! rm -f "$job"; then
    give_up "The system of the Kindle cannot be changed."
  fi
  close || give_up "Paper is removed. Restart the Kindle now."
fi
[ -n "$PAPER_OPEN" ] || rm -rf /var/local/bathynomos-paper /var/local/bathynomos-paper.new \
  /var/local/bathynomos-paper-starts
say "Paper no longer opens by itself."
