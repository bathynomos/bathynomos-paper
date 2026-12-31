# 0012: What is listened to from a server

Status: accepted (2026-12-31).

## Context
Music and audiobooks are often on a server that the reader has linked already for their books. The application Audio has the lists, the accounts and the downloads of such servers, in `bathynomos-audio-core`.

## Decision
- **The servers are those of Paper.** One that is linked for the books and that has sounds too serves both, without being linked again. The lists are kept, so that the tab opens at once and without a network.
- **Music comes from Jellyfin, audiobooks from Audiobookshelf.** What gathers the lists keeps one apart from the other, and an Audiobookshelf, which has no books to read, is linked from the same page as the others.
- **The last place in a book wins, whatever the device.** Paper asks its server where the listener is when it asks what it has, and each time a book goes on; it tells it where they stop. A book that goes on keeps the date of its former place for half a minute, so that a later place of another device, learnt meanwhile, still wins. What could not be told is told the next time.
- **Audio and the device's own files are in one list.** A mark tells what is only on the server, and the same button as in the library leaves only what is on the device.
- **A sound is read from the server by pieces**, asked for one after the other as it is played, and never written: `paper::audio::far` gives the decoder of [ADR 0011](0011-paper-decodes-what-is-listened-to.md) something that it reads as a file. A copy, once there is one, is read in its place.
- **A server that says nothing holds nobody**: each request has a thread of its own, and the player leaves what it waits for as soon as the listener wants something else.
- **An album is downloaded whole**, by the downloads of `bathynomos-audio-core`. The page of the downloads shows them beside the books, though each kind has its own queue.
- **Without a network, what is not there asks for the Wi-Fi**; what is there never does.

## Alternatives rejected
- **Download before playing:** minutes of waiting for one song.
- **One queue for the books and the sounds:** the two cores each keep their own, with what they need to go on after a stop. Joining them would have each know the other's files.

## Consequences
- A server that does not answer pieces of a file (HTTP ranges) is only heard from its copies.
- Removing a server removes the copies that came from it.

## What would change it
A core that is common to what is read and to what is listened to.
