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
- **The volume has 24 steps of 2.5 dB**, where that of `audiomgrd` (`speakerVolume`) has eight, far apart at the bottom. Two steps of Paper are one of the system, from its fourth on, where it starts by itself; the others, and all that is quieter, are made by Paper, which scales its own samples. The system is never above its fourth step unless the reader chose as much, so that the interface of the maker is not too loud once Paper ends. Paper keeps the step, and has the system follow it. What Paper does itself is heard once the samples already given have been played, a second or so later: until then, one step louder may sound like two.
- **What a device is** comes from the class that it tells, which the system keeps in `bt_config.conf`: the service lists only a name and an address.
- **Bluetooth has a thread of its own**, and each step an end: the service may not answer. The commands of `lipc` give up by themselves, after twenty seconds at most. The light, the Wi-Fi and the pages never wait for it, nor does Paper wait more than two seconds for it to end.
- **It stays as the reader left it**, off at first, and comes back with the device after a sleep, even where the service had turned it off for want of a sound. Awake, Paper leaves the service that choice.
- **What Paper plays is told as the player of the system would**, on the bus where the service listens. Without that word, it lets the headphones go after twenty minutes (`btfd.btpowersave.timeout`), sound or not.
- **The buttons of headphones** come as `BTavrcpCommand`, with a number: play, pause and stop, next, previous. In an audiobook the last two go 30 seconds on and 15 back, in music to another song. Paper tells in `BTplaybackData` whether it plays, as the button of many headphones asks for the contrary of what they were told. Asked to play while it does, it pauses, for those that never ask for a pause. What the numbers mean was read in the service of the firmware 5.14.2, and not yet confirmed by real headphones.
- **What fails is explained in the log**, with the last lines of the system about it. They are those written since the reader asked, without the addresses nor the names of what was seen.

## Alternatives rejected
- **`ace_bt_cli`**, the maker's tool for tests: it reads one order at a time from a prompt, and beside the service, which goes on.
- **The stack of [kindle-hid-passthrough](https://github.com/zampierilucas/kindle-hid-passthrough)**: it takes the radio from the system, without any sound.
- **Paper alone making the volume, with the system at its loudest**: each step would be exact, but the interface of the maker would then play at full volume.
- **`triggerBTscan`** to search: on later firmwares it pairs by itself with what it finds.

## Consequences
- The service only finds what plays sounds. A page turner needs more ([ADR 0013](0013-the-remotes-that-the-system-can-hear.md)).
- What works follows the firmware: later ones count more uses.

## What was tried
The service of the firmware 5.14.2 was read, and its orders played in [eink-emulator](https://github.com/katadelos/eink-emulator) with a stand-in for it: turning on and off, searching, pairing, a refusal, a connection, the sound, a service that never answers, sleep and wake. `kindle/src/bluetooth/worker.rs` has tests of the order of things. The service itself was then turned on there: it starts, and Paper tells that the radio does not follow.

On a real Kindle, headphones were paired and connected, and played the short sound. The volume was then played in the emulator, with the real `audiomgrd` and without anything to hear; that and the classes were not tried on a real Kindle yet.

The sound went on in the emulator behind the picture shown asleep, long past the time when the device stops. A real Kindle then played for twenty minutes, asleep and at its pace, until the service let the headphones go, as it had not been told of the sound. The service takes that word in the emulator; a longer sound was not heard on a real Kindle yet.

That two steps of Paper are as far apart as one of the system comes from the curve of its mixer (`libmixerCommon`): 5 dB between its last steps, and up to 10 between its first. Whether headphones are given the same was not measured.
