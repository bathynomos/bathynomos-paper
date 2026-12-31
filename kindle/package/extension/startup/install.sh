#!/bin/sh
# Has BathynomOS Paper open as the Kindle starts. One file is added to the system of the
# Kindle, once; the programs go beside its settings, where a computer cannot change them.
# With `PAPER_OPEN`, Paper has the screen, and tells the reader itself what this ends with.

extension=$(cd "$(dirname "$0")/.." && pwd)
place=/var/local/bathynomos-paper
starts=/var/local/bathynomos-paper-starts
job=/etc/upstart/bathynomos-paper.conf
# In KB: twice the programs, and room for the system to go on.
room=65536
# What this ends with, for Paper to tell why.
needs_charge=2
needs_room=3

say() {
  echo "$1"
  [ -n "$PAPER_OPEN" ] || eips 2 2 "$1"
}
# `give_up <why> [<status>]`
give_up() {
  say "$1"
  exit "${2:-1}"
}

# The system is never left open, whatever ends this.
close() {
  trap '' HUP INT TERM
  trap - EXIT
  rm -f "$job.new"
  sync
  mntroot ro
}

# Later models check that nothing changed in their system.
if [ ! -d /etc/upstart ] || grep -q androidboot.veritymode /proc/cmdline; then
  give_up "Not possible on this Kindle."
fi
# The power must not go while the file is written.
[ "$(lipc-get-prop com.lab126.powerd battLevel)" -ge 50 ] 2> /dev/null \
  || give_up "Charge the Kindle above 50% first." "$needs_charge"
# shellcheck disable=SC2046 # Its words are the columns.
set -- $(df -kP /var/local | tail -n 1)
[ "$4" -ge "$room" ] || give_up "Not enough space in the system of the Kindle." "$needs_room"

say "Copying..."
rm -rf "$place.new"
mkdir -p "$place.new/startup"
for file in bathynomos-paper-kindle bathynomos-reader-pdf certificates.pem version run.sh start.sh startup/boot.sh; do
  if ! cp "$extension/$file" "$place.new/$file" || ! cmp -s "$extension/$file" "$place.new/$file"; then
    rm -rf "$place.new"
    give_up "The copy failed. Nothing was changed."
  fi
  chmod 755 "$place.new/$file"
done
sync
if ! rm -rf "$place" "$starts" || ! mv "$place.new" "$place"; then
  give_up "The copy failed. Choose this again."
fi

if ! cmp -s "$extension/startup/bathynomos-paper.conf" "$job"; then
  trap 'exit 1' HUP INT TERM
  trap close EXIT
  mntroot rw || give_up "The system of the Kindle cannot be changed."
  # It counts once it has its name, whole.
  if ! cp "$extension/startup/bathynomos-paper.conf" "$job.new" || ! sync \
    || ! cmp -s "$extension/startup/bathynomos-paper.conf" "$job.new" \
    || ! mv "$job.new" "$job"; then
    give_up "The start file could not be written."
  fi
  # Upstart reads it by itself.
  tries=0
  until initctl status bathynomos-paper > /dev/null || [ "$tries" -ge 10 ]; do
    sleep 1
    tries=$((tries + 1))
  done
  if [ "$tries" -ge 10 ]; then
    rm -f "$job"
    give_up "This Kindle does not accept the start file."
  fi
  close || give_up "Paper is installed. Restart the Kindle now."
fi
say "Paper opens at the next restart."
