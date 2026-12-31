#!/bin/sh
# Removes BathynomOS Paper from the Kindle, with all that it kept, once it has let go of the
# screen or is about to. The books stay.

extension=$(cd "$(dirname "$0")" && pwd)
storage=${extension%/extensions/*}

# First, for the Kindle to start as usual if the power goes from here.
PAPER_OPEN=yes sh "$extension/startup/remove.sh" || exit
cd / || exit
rm -rf /var/local/bathynomos-paper /var/local/bathynomos-paper.new \
  /var/local/bathynomos-paper-starts /var/local/bathynomos-paper-fetched
rm -f "$storage/documents/bathynomos-paper.sh" "$storage/WIFI_NO_NET_PROBE"
rm -rf "$extension"
sync
[ ! -e "$extension" ]
