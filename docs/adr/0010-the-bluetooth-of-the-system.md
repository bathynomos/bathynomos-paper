# 0010: The Bluetooth of the system

Status: accepted (2026-12-30), and confirmed by real headphones the next day.

## Context
Paper is to play audiobooks and podcasts, and later to hear a page turner. A Kindle with Bluetooth has no speaker nor sound card. Its system has jobs of its own for it, which run without the interface of its maker: `btmanagerd` holds the radio, `acsbtfd` pairs and connects, `audiomgrd` mixes the sounds and sends them.

## Decision
- **Paper drives `com.lab126.btfd`**, the service of `acsbtfd`, by its properties, and replaces nothing of it. The orders and the events are those of the maker's own page.
- **It is turned on for a use**, which the service counts: 2 for audiobooks, refused to a Kindle that has none (`isAudibleAvailable`), and 1 for the spoken interface. Paper asks for the first where it can, for the second if that did nothing, and turns both off.
- **A sound is given to `mplay`**, the player of the system, which gives it to the mixer.
- **A sound without an end is given to GStreamer**, which the system has too, as samples in its input: `mplay` moves about in its file, and takes no pipe. Paper decodes, the system plays.
- **Listening goes on while the device seems to sleep**, as what is downloaded does: Paper puts off its stop (`deferSuspend`), which the maker's own player also does.
- **The volume is that of `audiomgrd`** (`speakerVolume`), in its eight steps. The system keeps it, and Paper does not.
- **What a device is** comes from the class that it tells, which the system keeps in `bt_config.conf`: the service lists only a name and an address.
- **Bluetooth has a thread of its own**, and each step an end: the service may not answer. The commands of `lipc` give up by themselves, after twenty seconds at most. The light, the Wi-Fi and the pages never wait for it, nor does Paper wait more than two seconds for it to end.
- **It stays as the reader left it**, off at first, and comes back with the device after a sleep, even where the service had turned it off for want of a sound. Awake, Paper leaves the service that choice.
- **What Paper plays is told as the player of the system would**, on the bus where the service listens. Without that word, it lets the headphones go after twenty minutes (`btfd.btpowersave.timeout`), sound or not.
- **What fails is explained in the log**, with the last lines of the system about it. They are those written since the reader asked, without the addresses nor the names of what was seen.

## Alternatives rejected
- **`ace_bt_cli`**, the maker's tool for tests: it reads one order at a time from a prompt, and beside the service, which goes on.
- **The stack of [kindle-hid-passthrough](https://github.com/zampierilucas/kindle-hid-passthrough)**: it takes the radio from the system, without any sound.
- **`triggerBTscan`** to search: on later firmwares it pairs by itself with what it finds.

## Consequences
- The service only finds what plays sounds. A page turner needs another way.
- What works follows the firmware: later ones count more uses.

## What was tried
The service of the firmware 5.14.2 was read, and its orders played in [eink-emulator](https://github.com/katadelos/eink-emulator) with a stand-in for it: turning on and off, searching, pairing, a refusal, a connection, the sound, a service that never answers, sleep and wake. `kindle/src/bluetooth/worker.rs` has tests of the order of things. The service itself was then turned on there: it starts, and Paper tells that the radio does not follow.

On a real Kindle, headphones were paired and connected, and played the short sound. The volume was then played in the emulator, with the real `audiomgrd` and without anything to hear; that and the classes were not tried on a real Kindle yet.

The sound went on in the emulator behind the picture shown asleep, for twenty minutes, long past the time when the device stops. Without a radio its mixer is slower than a clock. What the emulator cannot tell is asked by a trial of an hour, on the card of the headphones: whether the connection holds, with the Wi-Fi and without, and what it takes from the battery, each minute in the log, with the buttons that are pressed. A real Kindle answered for twenty minutes: the sound went on asleep, at its pace, and then the service let the headphones go, as it had not been told of the sound. It takes that word in the emulator. The trial goes once it has lasted an hour.

## What would change it
A page turner that the service cannot connect while it plays.
