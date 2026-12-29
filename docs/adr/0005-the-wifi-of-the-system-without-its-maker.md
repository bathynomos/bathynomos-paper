# 0005: The Wi-Fi of the system, without its maker

Status: accepted (2026-12-29).

## Context
A Kindle joins networks by a service of its own, `wifid`, which holds the driver, the keys and the addresses. After each connection it asks a page of Amazon, and leaves the network when no answer comes: a network without internet, or where Amazon is refused, cannot be used. Its settings also offer to keep the passwords in the account of the reader.

The clock follows the servers of Amazon, and the system has no table of the time zones.

## Decision
- **Paper drives `wifid`** by its properties, and replaces nothing of it.
- **Off is asked of `cmd`**, by its `disableInterfaces`: with `wifid` alone, the system turns the Wi-Fi on again within seconds. `start.sh` ends this however Paper ends, and leaves the airplane mode in its place, which the system's own interface can end.
- **No page of Amazon is asked**: `start.sh` puts a file, `WIFI_NO_NET_PROBE`, on the drive. The start file of `wifid` looks for it, and then takes a network as it is.
- **A password is given to `wifid` alone**, with the setting that keeps it out of the account. Paper neither keeps nor logs it. That of a network that refused it is forgotten.
- **The time comes from `time.cloudflare.com`**, as on BathynomOS, when a network is there and the reader left this on. Without it, or offline, the reader sets the clock by hand.
- **The time zones are in the program**, with the names of their cities from the Unicode CLDR.

## Alternatives rejected
- **A `wpa_supplicant` of our own:** the driver, the keys and the addresses would have to be taken from the system at each start and given back at each end, for the same result.
- **The time of the system's own service:** it asks Amazon.

## Consequences
- The file stays on the drive after Paper ends. Without it, the usual interface asks its page again at the next start.
- `wifid` does not tell that a network refused the reader when it finds another one: Paper compares the name of the network that it settles on with the one that was wanted.

## What was tried
In [eink-emulator](https://github.com/katadelos/eink-emulator), whose network is open: search, joining, a name that does not exist, turning off and on, setting the clock. A network with a password was not tried.

## What would change it
A firmware whose `wifid` no longer looks for the file.
