# 0014: FFmpeg for what Symphonia does not decode

Status: accepted (2027-01-01). Amends [ADR 0011](0011-paper-decodes-what-is-listened-to.md).

## Context
Audiobooks also come in Opus, which is small, and in the formats of films: AC-3, E-AC-3 (Dolby Atmos) and AAC with six channels. Symphonia decodes none of them. Audiobookshelf converts only what it streams to a browser, and keeps six channels.

## Decision
- **Symphonia still opens every file**, and decodes what it can. For the rest, its packets go to FFmpeg, which takes no part in the files, the places, the tags or the chapters.
- **Only four decoders of FFmpeg are built**, `aac`, `ac3`, `eac3` and `opus`, and `swresample`, into the program: no program, no network, nothing of the firmware. They are under the LGPL 2.1 or later.
- **All the channels are mixed for two ears**: the voices of a film are in the middle one, which would be lost otherwise.
- **`FFMPEG_SOURCE` tells where its source is**, as `FBINK_SOURCE` does. A build for an e-reader fails without it. One for a computer then only lacks these formats.
- **A format that nothing decodes is told as such**, with what to do, and no longer as a damaged file.

## Alternatives rejected
- **libopus:** Opus alone, and the films would need FFmpeg anyway.
- **FFmpeg for everything:** Symphonia is memory safe, and does well what most files need.
- **A decoder of Opus in Rust:** for Opus alone too.

## Consequences
- A damaged file reaches C code. It only gets packets and the description of their sound, never the file.
- Building takes `make`, and a minute more.
- HE-AAC goes to FFmpeg too, when the file tells that it is. It was not tried.
- No AC-4, which FFmpeg does not decode either.

## What was tried
A whole chapter in Opus, heard to its end, and from its middle; a tone of AC-3, E-AC-3 and AAC in the middle channel only, heard in both ears, and one of Opus. As the processor of an e-reader runs it in an emulator, Opus takes 1.5 times what AAC does, which was 6 % of a core. Not yet on a real Kindle.
