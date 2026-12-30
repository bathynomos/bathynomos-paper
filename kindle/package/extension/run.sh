#!/bin/sh
# Becomes the program of this version, with what start.sh gives to any of them. What only
# this version needs goes here: start.sh may be older or newer.

programs=$(cd "$(dirname "$0")" && pwd)
# The servers that Paper and Tailscale trust, whatever the age of the firmware.
export SSL_CERT_FILE="$programs/certificates.pem"
exec "$programs/bathynomos-paper-kindle" "$@"
