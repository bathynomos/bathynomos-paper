# 0003: Opened above the interface of the maker as the Kindle starts

Status: superseded by [ADR 0009](0009-started-in-place-of-the-interface-of-the-maker.md) (2026-12-30) for what starts first, whose first rule and last alternative no longer hold. What is written on the Kindle, the count of the starts and the ways back are still those told here.

## Context
Paper is to be what one finds on turning a Kindle on. A recent Kindle that no longer starts may have no way back: no recovery without opening it is known for some models. So the start of Paper must not be able to stop that of the Kindle, and a Paper that does not work must not have to be removed by hand.

## Decision
- **The interface of the maker starts first**, as always, and Paper covers it. If Paper is missing, broken or refused, what is seen is the usual home. Paper waits for that home, and leaves the Kindle alone if it has not come after about three minutes.
- **A window of Paper is above those of the maker**, and draws nothing itself. The home goes on drawing beneath without reaching the screen, and draws itself again once the window is gone, which the end of the program is enough for, whatever ended it. The window manager is frozen meanwhile, so that it puts nothing above.
- **Paper keeps its window while the Kindle sleeps**, and draws the cover of the book there: nothing of the maker is seen from one page to the next. With a code, the maker has its screen and the finger back for the time of the sleep, since it waits for the code to say that the Kindle is awake.
- **One file is added to the system**, `/etc/upstart/bathynomos-paper.conf`, which only runs a script, so that it has no reason to change. No file of the maker is touched, nothing of the maker waits for it as the Kindle starts, and it does not start again by itself. The system is only opened for writing when that file is missing or differs, with the battery above 50%, and an end cut short closes it again. The file takes its name once it was written whole and read again.
- **All the rest is in `/var/local`**, where the Kindle keeps its settings: the programs, copied from the drive, and the count of the starts. A computer that empties the drive, or a package copied by half, cannot break the start.
- **A start is good once Paper has answered the reader**: the screen was touched, then drawn again without a fault. Until then it counts as a failure, so that a Paper that hangs until the power is held is one. Paper cannot see the ink: a blank screen that it believes drawn, and that is touched, passes for good. After two in a row, the Kindle starts as usual until Paper is asked for again.
- **A Kindle that is turned off properly before that** may never have been touched. Five such starts are allowed, and no more, in case it is Paper that has it turn off.
- **A file on the drive named `paper-off`**, with any extension, does the same from a computer.
- **A Kindle with a code starts as usual**, because only the interface of the maker asks for it.
- Paper opens once each time the Kindle starts, and again only if it fails after it answered the reader.

## Alternatives rejected
- **Start in place of the interface of the maker:** faster, with more memory, but nothing is behind a Paper that fails, and other services watch that interface. It may come later, measured.
- **Change a file of the maker to start earlier:** an update or a power cut can leave it broken.
- **A chance to touch the screen at each start:** ten seconds lost every time, for what a count does.
- **A start that is good after some minutes:** a Paper that hangs is then as good as another.

## Consequences
- The usual home is seen for a moment before Paper.
- An update of the maker may remove the file: the Kindle is then as before.
- A factory reset removes the programs, and leaves a file that starts nothing.
- After two failures, Paper is asked for again from KUAL.
- If the interface of the maker fails beneath Paper, it starts again without being seen. On a Kindle with a code, where Paper is opened from KUAL, it may fail again without its window manager: the Kindle then restarts by itself.

`kindle/package/check-startup.sh` plays these cases under a real Upstart and the shell of BusyBox. Its power cuts keep what was not written to the disk yet.

The firmware 5.19.2 of a Paperwhite 5 was run in [eink-emulator](https://github.com/katadelos/eink-emulator), which changes some of its start files to run without the real hardware. Seen there: Paper opened by itself after the home, touched, left, killed, put to sleep and woken, turned off while open, and removed. What a real Kindle does, and one of another firmware, is unverified.

## What would change it
A way to repair a Kindle that does not start, or the figures of a Kindle without the interface of the maker.
