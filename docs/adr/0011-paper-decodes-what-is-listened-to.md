# 0011: Paper decodes what is listened to

Status: accepted (2026-12-31).

## Context
The player of a Kindle opens the audiobooks of its maker's shop, and others as they come: neither their chapters, nor where the listener was, nor a timer. The GStreamer of the system has no decoder for most of what a reader copies, and changes with the firmware.

## Decision
- **Paper decodes**, with [Symphonia](https://github.com/pdeljanov/Symphonia), in the crate `sound`: MP3, AAC in M4A and M4B, ALAC, FLAC, Vorbis and WAV. The system only takes samples ([ADR 0010](0010-the-bluetooth-of-the-system.md)).
- **`sound` reads the chapters of an M4B itself**, and finds a place in one: Symphonia tells no chapter, and counts the cover as a track. It also tells which MP3 files have frames of one length, where a place is found at once: in the others, all that comes before is read, which takes seconds in a book of one long file.
- **One player for the whole program**, not of a page: the sound goes on whatever is on the screen, and asleep. What the listener asks is so at once, even when the system takes no more samples: the player ends that sound from outside. It pauses when the headphones leave, and under 10 % of battery.
- **The audiobooks are those of a directory beside the books**, `audiobooks`. A directory in it is one book, whose files follow each other. What was read of their tags is kept, for files that have not changed. Music is in `music`, sorted in the same way: an album is a book whose files are its songs, and only the place in a book is kept.
- **The place is kept each minute**, and when the sound stops, by the path of the book in that directory.
- **The tab is only there on a device that has Bluetooth**, and what takes the samples: no other plays a sound.

## Alternatives rejected
- **Give the files to the system:** its formats, without chapters.
- **FFmpeg:** all formats, in C, to build and to follow for each maker.

## Consequences
- No HE-AAC nor Opus, which Symphonia does not decode. Such a file is said to be unreadable, or is not listed.
- An MP3 made by joining others end to end may tell the length of the first alone, and Symphonia then ends there.
- Nothing plays faster yet: it takes a stretching of time.

## What was tried
In the emulator, with a stand-in for the service of Bluetooth and the real mixer: a book of one file with its chapters and its cover, one of five files, a chapter chosen, the bar, the volume, a novel read meanwhile, the timer, asleep, and the end of a chapter that stops the sound there. Decoding takes 6 % of a core. Not yet on a real Kindle.

## What would change it
A firmware without `gst-launch-0.10`, which later ones replace.
