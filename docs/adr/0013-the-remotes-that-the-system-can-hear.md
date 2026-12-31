# 0013: The remotes that the system can hear

Status: accepted (2026-12-31). Unverified: no real page turner was tried, nor any real Kindle.

## Context
The service of the system only finds what plays sounds ([ADR 0010](0010-the-bluetooth-of-the-system.md)). A page turner is a keyboard with two keys, most often by Bluetooth Low Energy. In the firmware 5.14.2, `libbluetooth.so` can connect one and give its keys to the kernel (`/dev/uhid`), but `btmanagerd`, which holds the radio, never starts that part. The firmware 5.19.2 does.

What works today is not to be lost for it: the headphones, and the sound that goes on asleep.

## Decision
- **A library of ours starts that part**, loaded in `btmanagerd` (`LD_PRELOAD`). It wraps the last function that the program calls before the radio can be turned on, `bthal_gatt_hal_init`. It finds what it needs by its name, and does nothing where a part is missing.
- **Nothing of the system is changed.** `initctl start btmanagerd LD_PRELOAD=...` gives the library to that start of the job alone, and to what `upstart` starts again after a crash: a restart of the Kindle, or a plain start of the job, has the program as its maker has it. `/dev/uhid`, which is made anew at each restart, is given to the user of `btmanagerd`.
- **The service of the maker stays**, and pairs and forgets remotes as it does headphones. The library only searches them, which also has the service pair them by Low Energy, and connects them. Paper talks to it through a socket.
- **What Paper hears is what tells that a remote is connected**: its keys, in `/dev/input`, that Paper keeps from the system. They come and go with it.
- **The remotes are only woken for who needs them**, as Bluetooth has to be off meanwhile: when the reader searches, when they turn it on with nothing paired, or when a remote is paired. What was heard is connected again. With headphones alone, nothing changes until a search.
- **At the first fault, Bluetooth comes back without it**: both programs are started again as their maker has them if they do not answer within about fifteen seconds, if Bluetooth does not turn on, or if `btmanagerd` ends. The two are stopped and started in one go that Paper cannot cut by ending. Paper then leaves the remotes asleep until it opens again.
- **Only the firmwares that were tried have it**, by a list in `kindle/src/bluetooth/remotes.rs`.
- **Bluetooth stays on for a remote**: the service turns it off for want of a sound, and Paper turns it on again.

## Alternatives rejected
- **The stack of [kindle-hid-passthrough](https://github.com/zampierilucas/kindle-hid-passthrough)**: it was seen to work on a real Paperwhite 5, but takes the radio from the system, without any sound. It is the way to go if this one fails on the real radio.
- **`ace_bt_cli`**, the maker's tool for tests: it pairs a remote, which is then let go without a key heard.
- **A change of `/etc/upstart/btmanagerd.conf`**: a fault would outlive a restart.

## Consequences
- The remotes by Bluetooth Low Energy are found, and not those by classic Bluetooth, which the search of the service leaves out.
- The library stays until the Kindle restarts, also once Paper is closed, when nobody would take it out if it made `btmanagerd` end.
- If Paper ends in the seconds when both start again, Bluetooth may stay off until the reader turns it on.
- The keys that turn the pages are the arrows, the page keys and the space bar.

## What was tried
The programs of the firmware 5.14.2, `btmanagerd`, `acsbtfd` and `audiomgrd`, were run on a computer with [Rootcanal](https://android.googlesource.com/platform/packages/modules/Bluetooth/) as the radio, and with headphones and a remote made with [Bumble](https://github.com/google/bumble). The Bluetooth of Paper drove them: the remote was found, paired, connected beside the headphones, disconnected, connected again and forgotten. It came back by itself after Bluetooth was turned off and on, and after both programs were started again, and so did the headphones. With `btmanagerd` killed or stuck as it started, Bluetooth came back with the headphones and without the remote. A sound played meanwhile with the remote connected, in an earlier trial of the same calls. Paper ended as both programs were being started again, and Bluetooth answered afterwards. The jobs were tried apart, with the `init` of the firmware.

The simulated radio leaves out a remote that is asked for by its identity, which the Bluetooth standard has it accept in the "device privacy mode" that the system asks for: that order was corrected on its way. Whether the radio of a real Kindle does as the standard says is to be seen as a remote is disconnected, then connected again.

Left out: the real radio shared by a sound, a remote and the Wi-Fi, the range, the battery, a sleep, and the kernel, which was a stand-in from `/dev/uhid` on.

## What would change it
A fault on a real Kindle, or a firmware that starts that part by itself.
