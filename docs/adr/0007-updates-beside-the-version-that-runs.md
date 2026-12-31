# 0007: Updates beside the version that runs

Status: accepted (2026-12-30).

## Context
A new version came with a cable, copied over the last one. A copy cut short, or a version that does not start, left nothing to read with. Over Wi-Fi, nobody is there to copy the last one again.

## Decision
- **Nothing is asked of the network until the reader opens the page of the updates**, which says what is new. Nothing is fetched until they ask for it.
- **What is fetched is signed.** The package is that of the release, with an Ed25519 signature beside it, and the public key is in the program. The version that is in the package has to be the one that the release tells, and newer than the one that runs: an older one, signed too, is refused.
- **A version goes beside the others.** On a Kindle, it is written whole in `/var/local/bathynomos-paper-fetched`, then takes its name at once. The one before is kept, and the programs that a computer copied are never changed. Nothing goes in the system of the maker.
- **What starts Paper is always the script of the package that a computer copied**: `start.sh` takes the screen, chooses the version and gives the screen back. A fetched version that has answered the reader puts its own `start.sh` there for the next time. If that one were broken, the usual interface would still be there, and a computer could copy a package. It renews the menu that KUAL shows from the drive in the same way, wherever Paper opened from: a menu only names scripts that the packages already copied have. The scripts that Paper runs itself ([ADR 0009](0009-started-in-place-of-the-interface-of-the-maker.md)) are renewed there too. Each version has its own `run.sh`, which becomes its program: what only a version needs is there, and comes and goes with it.
- **It is on trial until it answers the reader.** It has a mark, which comes with it under its name, and which Paper takes away at the first touch that it answers. If it ends with an error before that, `start.sh` runs the one before in its place at once. If the mark tells at the next start that it was run, it is left too. The page of the updates then says so. It is not left when it ended properly without a touch, or was turned off with the Kindle, up to five times. Only one that answered the reader is kept to come back to, from the page of the updates: the last one is removed, and what remains opens.
- **What a computer brings wins**: a fetched version remembers the number of the package that it was put over, and only runs from there. Where Paper also opens as the Kindle starts, it does so from a copy of the package: the reader chooses to install it there again after each new one, and until then a fetched version only opens from one of the two.
- **Paper brings the certificate authorities of Mozilla**, those of a firmware being as old as it is. A device whose maker does not update it any more would one day find no release. An authority that its owner added to the firmware does not count.
- **Amazon's updates stay out while Paper is open**: the two jobs that fetch them, `otaupd` and `otav3`, are stopped, and the one that installs them waits for theirs. They are given back with the rest when Paper is left.

## Alternatives rejected
- **To write over the package of the drive:** a computer may show the drive meanwhile, its file system has no journal, and the last version would be gone.
- **To search from time to time:** it wakes the Wi-Fi of a device that is made to last weeks.
- **The sum of the file that GitHub tells:** whoever could change the release would change the sum.

## Consequences
- The next `start.sh` may be older or newer than the version that it runs. The arguments that it gives are those that every version accepts: a new one is added in `run.sh`, and what the script itself knows is told by its environment.
- Three versions may be in the system for a moment, of about 20 MB each. The copy of the package that lies there while it runs ([ADR 0008](0008-the-drive-goes-to-the-computer.md)) goes once a fetched version runs. A fetch that would leave less than 32 MB to the system is refused.
- The private key is needed for each release ([how to release](../releasing.md)).

## What was tried
In [eink-emulator](https://github.com/katadelos/eink-emulator), with a server in place of GitHub: a version that starts, one that fails at once, one that is given up halfway, and no answer. Under a real Upstart, `kindle/package/check-startup.sh` tries the versions that fail, that hang until the power is cut and that nobody touches, a script that is broken, and a package copied since. Then on a real Kindle: updates from one version to the next.
