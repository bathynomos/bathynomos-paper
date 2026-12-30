#!/bin/sh
# Removes the versions of BathynomOS Paper that were fetched: the package that a computer
# copied opens again.

fetched=/var/local/bathynomos-paper-fetched

if pidof bathynomos-paper-kindle > /dev/null; then
  eips 2 2 "Leave Paper first."
  exit 1
fi
rm -rf "$fetched/paper.new" "$fetched/copied" "$fetched/failed"
for version in paper-before paper; do
  rm -rf "$fetched/gone"
  # At once: with only a part of it left, it would still be opened.
  [ ! -e "$fetched/$version" ] || mv "$fetched/$version" "$fetched/gone"
done
rm -rf "$fetched/gone"
eips 2 2 "The copied version of Paper opens again."
