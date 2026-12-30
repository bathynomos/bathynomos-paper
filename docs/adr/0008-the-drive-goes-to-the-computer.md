# 0008: The drive goes to the computer, and Paper comes back after

Status: accepted (2026-12-30). Replaces [ADR 0004](0004-the-drive-is-shown-as-that-of-a-phone.md).

## Context
Paper showed its books to a computer as a phone does, with MTP, so as to stay open. A Mac needs an application for that, and what is known of a Kindle is another way: it says that it is connected, the computer has a real drive, and an eject gives the Kindle back. That way costs a pause in the reading, which nobody does with a cable in the hand.

## Decision
- **The computer has the drive of the maker**, and Paper has a screen that says so. When the computer ejects it, or the cable is pulled, Paper opens again where the reader was: the same book at the same page, or the same part of Paper.
- **`volumd`, the service of the system, moves the drive.** It knows the port of each model, and unmounts, gives and mounts as it does for the interface of the maker. It is frozen the rest of the time, since it would not wait for Paper to let go of the books, and only runs for the switch.
- **Paper ends to let go of them.** It keeps where the reader is, and ends with a status that `start.sh` knows. A small run of the same program then draws the screen, has the drive given, waits, and takes it back. No file of the drive can stay open by mistake in a program that is gone.
- **Nothing that runs meanwhile is on the drive.** `start.sh` goes on from a copy of itself in memory, and the programs of a package that is on the drive are copied to `/var/local/bathynomos-paper-fetched/copied`. If that would leave less than 32 MB or so to the system, Paper keeps the drive.
- **The file system is checked if the cable was pulled**, with the `fsck.vfat` of the firmware, which is told by the port that still has the drive. After an eject, there is nothing to check.
- **A Kindle that has another way with computers keeps its drive while Paper is open**: `volumd` does not tell where the drive is, or the port has none to give. It is known before the cable is followed.
- **A Kindle with a code keeps its drive while Paper is open**: only the interface of the maker asks for the code first.

## Alternatives rejected
- **MTP** (ADR 0004): no drive on a Mac, and a protocol of ours to keep, for a reader who does not read during a copy.
- **To give the drive ourselves**, without `volumd`: its other programs would not be told, and each model has its port.
- **To close every file and stay open:** a library, a novel being counted or a download may hold one more. The end of a program leaves none.

## Consequences
- Paper takes some seconds to give the drive, and some more to come back.
- Books are only read, and copied from a server, while the Kindle has its drive.
- Only a cable that is plugged in while Paper is open counts. Plugged in as Paper starts, or left there after an eject, it is to be unplugged and plugged in again: the computer finds the Kindle again each time that it sleeps, which gave it the drive by itself in 0.4.
- The programs are twice on the device, about 20 MB.
- The interface of the maker still holds some files of the drive as it goes, as it does without Paper: `volumd` unmounts it all the same.

## How it was tried
On the firmware 5.14.2 of a Paperwhite 5, in [eink-emulator](https://github.com/katadelos/eink-emulator), with the module of the drive in place of that of the network, and a script for a computer: a book copied, then the drive ejected, and the cable pulled with a comic open. `kindle/package/check-startup.sh` tries `start.sh` with a computer that wants the drive, and with a drive that does not come back.

A false cable, found again after an eject, does not take the drive. Unverified: a real computer that finds a Kindle again as it sleeps, a cable that is unplugged during a sleep, and the charge meanwhile.
