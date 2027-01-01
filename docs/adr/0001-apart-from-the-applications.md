# 0001: Apart from the applications, on the same core

Status: accepted (2026-12-29), amended (2027-01-01: the core is in the repository of BathynomOS).

## Context
Reader for the Kindle was an application of [bathynomos-apps](https://github.com/bathynomos/bathynomos-apps), opened from a menu above the usual interface. It is to become what one finds on turning the device on, with a home, settings, sleep and the copy of books over USB. None of this concerns the other applications, whose releases, rules and tests are those of phones, televisions and computers.

## Decision
- The program, its screens and its package move here. bathynomos-apps drops them once a package comes from here.
- The core of Reader is in the repository of BathynomOS, with that of what listens, beside the library that draws the interface. Paper pins one revision for all of them.
- Paper has its own version and its own releases.

What keeps it at one with BathynomOS is what it takes from there: the core of Reader for books, servers and places, `bathynomos-design` for icons and typing, and the words of the applications.

## Alternatives rejected
- **Stay in bathynomos-apps:** one version and one release for a system and for applications, and a device's start-up files among packages for phones.
- **Start from KOReader**, which knows many devices: it is a whole application of its own, in another language and under the AGPL, with other words, other screens and no part in common with BathynomOS. It is read for what it knows of the devices.
- **A copy of the core:** the same faults would be repaired twice, and places would stop agreeing.

## Consequences
- A change to the core that Paper needs takes two pull requests: one there, then the revision here.
- The program that draws PDF files comes from the same revision, and is built here with the rest.

## What would change it
Changes to the core that would nearly always be for Paper alone.
