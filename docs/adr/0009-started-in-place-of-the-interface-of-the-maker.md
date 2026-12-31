# 0009: Started in place of the interface of the maker

Status: accepted (2026-12-30), and tried that day in an emulator, then on a real Kindle.

## Context
With [ADR 0003](0003-opened-above-the-interface-of-the-maker.md), a Kindle that is turned on starts the interface of the maker, shows it, and then covers it with Paper. It takes a minute, is seen for a moment, and keeps about 100 MB and half of the work of the processor at rest for something nobody looks at. It started first so that something is behind a Paper that fails.

## Decision
- **The interface of the maker waits for the end of Paper.** The file that is added to the system is a task of Upstart, `start on starting lab126_gui`: the system holds that interface until the task is over, whatever ends it. A Paper that is missing, broken, refused or left is then followed by the usual start, whole and unchanged, and not by an interface that has to be brought back.
- **What gives the Kindle back waits for nothing that may hang**, since the usual interface waits for it: the services start and the Wi-Fi is freed on their own.
- **A start that hangs is ended by the reader**, who holds the power button, as with any other. The count of ADR 0003 leaves the third start to the interface of the maker.
- **The windows and the services of the system stay**: X, powerd, wifid, volumd. Only the interface above them waits.
- **Paper stands in for that interface where the system asks for it.** powerd ignores its button until `com.lab126.kaf` says that it has started, and waits for `com.lab126.pillow` when the button is held. Paper takes these names on the bus of the system if nobody has them, answers to the first that it has started, and to all the rest that there is no such property. They are free again as soon as it ends.
- **As the Kindle turns off, Paper stays until the windows are gone**, and the interface that waits is told to stop: it would start in the middle of it. Paper is ended if it is still there after 20 seconds. It tells an empty battery itself, for the same reason.

- **The reader turns it on and off in Paper**, since the later jailbreaks have no KUAL. Paper runs the same scripts as KUAL, from the drive. The programs that it may run from stay until the next start, and the switch is not shown where the start is refused: a system that checks itself, or a Kindle with a code.
- **Paper removes itself in the same way**: the file of the system first, for the Kindle to start as usual if the power goes from there, then its programs and its directory of the drive. It lets go of its log before that, and restarts the Kindle after.

## Alternatives rejected
- **Start both, then stop the interface of the maker once Paper has answered:** the reader waits for both, and the way back has to be made by hand each time.
- **Change or remove a file of the maker:** an update or a power cut can leave it broken.
- **Do without its windows too:** the picture of a sleeping Kindle, its keyboard and its boot belong to them, and the memory that is won is small.

## Consequences
- Paper is the first thing that is seen after the picture of the start.
- Leaving Paper takes about a minute, the time of the usual start.
- The device uses about 110 MB in place of 230 at home.
- What the interface of the maker did for the system and nobody asks for yet is not known in full: the warning of a drive that is full is one.

Tried in the emulator: a start, sleep and wake, a button that is held, restart, power off, an empty battery, a computer that takes the drive and gives it back, and Paper left for the usual home. `kindle/package/check-startup.sh` plays the failures, the power cuts and the updates under a real Upstart. Then on a real one: the start, the button, the cable, and a sleep of some minutes. Not tried: a whole night asleep, and a battery that is really empty.

## What would change it
Another interface that starts in another way: the later firmwares were not looked at.
