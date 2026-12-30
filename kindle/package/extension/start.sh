#!/bin/sh
# Gives the screen to BathynomOS Paper, and then back to the system of the Kindle.
# Usage: start.sh [<drive of the books> <directory to empty once Paper answers>]

programs=$(cd "$(dirname "$0")" && pwd)
storage=${1:-${programs%/extensions/*}}
extension=$storage/extensions/bathynomos-paper
starts=$2
running=/var/tmp/bathynomos-paper
stopped=$running/stopped
# Programs cannot run from the drive of the books.
fetched=/var/local/bathynomos-paper-fetched
# Without tmd, the storage of a Kindle was reported to fill up within days (KOReader issue
# 16630): it stays.
services="stored webreader kfxreader kfxview todo rcm archive scanner otav3 otaupd"

# It takes a moment to come: a second touch on it does nothing. What a run that was
# cut short has left there does not count.
if ! mkdir "$running" 2> /dev/null; then
  pidof bathynomos-paper-kindle > /dev/null && exit 0
  grep -q start.sh "/proc/$(cat "$running/pid")/cmdline" 2> /dev/null && exit 0
fi
echo $$ > "$running/pid"
touch "$stopped"

# The language of the reader.
if [ -r /var/local/system/locale ]; then
  . /var/local/system/locale
  export LANG
fi

is_turning_off() {
  initctl status shutdown | grep -q start/
}
# Those that have windows come back with the interface when it is gone: one that starts
# without it fails, and the Kindle restarts after a few failures.
can_start() {
  case $1 in
    stored | webreader | kfxreader | kfxview | scanner)
      initctl status x | grep -q start/running && initctl status framework | grep -q start/running
      ;;
  esac
}
# Paper ends the programs that it fetched, unless it was cut short.
end_fetched() {
  for program in /proc/[0-9]*/exe; do
    case $(readlink "$program") in
      "$fetched"/*)
        started=${program%/exe}
        kill -KILL "${started#/proc/}"
        ;;
    esac
  done
}
give_back() {
  trap '' HUP INT TERM
  trap - EXIT
  "$programs/usb.sh" give "$running"
  end_fetched
  killall -CONT awesome volumd
  # The interface of the system cannot end a Wi-Fi that is kept off, but it can end the
  # airplane mode.
  if lipc-hash-prop -n com.lab126.cmd disableInterfaces | grep -q 'wifi = (1)'; then
    lipc-set-prop com.lab126.cmd wirelessEnable 0
    echo '{ wifi = (0) }' | lipc-hash-prop com.lab126.cmd disableInterfaces > /dev/null
  fi
  while read -r service; do
    is_turning_off && break
    can_start "$service" && start "$service"
  done < "$stopped"
  # As the home button of the Kindles that have one.
  is_turning_off || lipc-set-prop com.lab126.appmgrd startdefault 0
  rm -rf "$running"
}
trap give_back EXIT
trap 'exit 1' HUP INT TERM

# A computer would take the books away while they are read: Paper shows them to it itself.
killall -STOP volumd
# The menu that started this has closed.
sleep 1
# The window manager would put other windows above Paper.
killall -STOP awesome
for service in $services; do
  stop "$service" && echo "$service" >> "$stopped"
done
shown=
"$programs/usb.sh" take "$running" && shown=$running/usb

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

# What a run that was cut short has left would stand in the way.
end_fetched
mkdir -p "$storage/books" "$extension/kept"
"$programs/bathynomos-paper-kindle" --kept "$extension/kept" --programs "$fetched" ${starts:+--starts "$starts"} \
  ${shown:+--usb "$shown" --drive "$storage"} "$storage/books" 2> "$extension/log.txt"
