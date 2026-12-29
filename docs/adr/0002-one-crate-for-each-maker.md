# 0002: One crate for each maker

Status: accepted (2026-12-29).

## Context
The first device is a Kindle. Others are to follow, some by other makers, such as PocketBook. All are Linux with a screen of electronic ink and a touch panel; each maker has its own services for the light, the battery, the network and sleep, and its own way to open a program.

## Decision
- `paper/` holds everything the reader sees. It knows a device by the trait `Device` and its events alone.
- Each maker has a crate, which implements the trait, holds the program and its package, and is the only one to name the maker, its services and its files. Models of one maker differ there, by what the device tells of itself rather than by a list of names where that is possible.
- What differs between devices reaches `paper` as a value: the size of the screen, the steps of the light, whether it has a warmth.
- The part of a crate that a second maker needs as it is moves to a crate for both, in the pull request that needs it. FBInk, which moves the ink of a Kindle, also knows other makers' screens, and the panel is read through the interface of Linux: the screen and the finger are the likely ones. The cable is in a crate of its own from the start ([ADR 0004](0004-the-drive-is-shown-as-that-of-a-phone.md)): it knows Linux and no maker.

## Alternatives rejected
- **One program for all the makers, which finds out where it runs:** FBInk is built for one maker, and so are the packages.
- **Common crates from the start:** with one maker, what is common is a guess.

## Consequences
The compiler holds the rule: `paper` does not depend on a maker's crate.

## What would change it
A device whose system is not Linux.
