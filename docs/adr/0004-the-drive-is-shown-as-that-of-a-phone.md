# 0004: The drive is shown to a computer as that of a phone

Status: accepted (2026-12-29), and tried that day in an emulator. To be tried on a real Kindle, and with Windows, before it is released.

## Context
A Kindle such as the Paperwhite 5 gives its whole drive to the computer: nothing on the Kindle can read it meanwhile, and a cable pulled too early can damage it. Paper reads its books there, keeps its places there, and so could not stay open. The kernel of these models also has what a program needs to answer a computer by itself.

## Decision
- **Paper speaks MTP**, the protocol of phones. The computer asks for files one by one, and Paper writes them: the drive stays its own, and one can read during a copy.
- **It is a crate of ours, `mtp/`**, which knows the FunctionFS of Linux and no maker. No library in Rust has this side of the protocol, and the programs in C that have it would be one more process to watch and to talk to.
- **A file counts once it is whole.** Until then it has a hidden name, and the one that it replaces stays. A copy that is given up, or a cable that is pulled, leaves nothing, and what remains of a Paper that ended meanwhile is removed at its next start.
- **What the computer does not see, it cannot write to**: the names that start with a dot, and the `system` folder of the Kindle. A folder that it removes goes with all that it has, but a single command never removes everything.
- **The books are looked for again** two seconds after the last change.
- **The module of the maker is lent, with its settings**: `usb.sh` removes `g_mass_storage`, and loads it as it was when Paper ends, whatever ended it. A start of the Kindle does the same, since nothing is written to its system.
- A Kindle without that module has a transfer made by its maker, and one with a code only shows its drive once it was typed: neither is changed.

## Alternatives rejected
- **Close the books and give the drive away**, as KOReader does on other devices: no reading meanwhile, a pulled cable can damage the drive, and the maker's own transfer already does it once Paper is left. It may come as a second choice for a Mac.
- **A second drive in a file:** safe, but the computer does not see the books that are there.

## Consequences
- A Mac needs an application, such as OpenMTP.
- The computer is not told when Paper itself removes or adds a file: it sees it when it looks again.
- Only a copy to the Kindle keeps it awake. One from it is not known to be cut by sleep, and not known not to be.
- Files of 4 GB or more are refused: the drive cannot hold them.

## How it was tried
- With libmtp 1.1.21, in a virtual machine whose kernel (Debian, 6.12) has a USB cable to itself, `dummy_hcd`: `cargo run --package bathynomos-mtp --example serve` shows a folder there. Files of all sizes sent and read back the same, folders, names in Chinese, copies given up on both ways, the cable pulled at rest and during a copy. This cable takes a short answer that nobody reads yet, which a real one may not: that all of a file was read before the answer is checked by the tests of the crate.
- On the firmware 5.19.2 of a Paperwhite 5, in [eink-emulator](https://github.com/katadelos/eink-emulator): a comic was copied and appeared, files were read back the same, and the module of the maker came back after Paper ended, was killed, or was cut short with its script and opened again. The computer there was a script: no cable was plugged or pulled, and `g_mass_storage` was loaded by hand, with the settings of its start files, because the emulator keeps the port for its network.

What a real Kindle does is unverified: the cable plugged and pulled, the charge, sleep during a copy, and a computer that is plugged in when Paper ends.

## What would change it
A computer that many readers have and that does not see the books.
