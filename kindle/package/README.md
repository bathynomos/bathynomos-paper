# Package for a Kindle

> [!WARNING]
> Only for a jailbroken **Kindle Paperwhite 5 (11th generation, 2021)**, the one model Paper was tried on. The [table of devices](../../README.md#devices) tells with which firmware, and will hold the next ones.

One archive, `bathynomos-paper-kindle.zip`, holds static programs, so that the libraries of the firmware do not matter.

To install it, extract the archive at the root of the Kindle's drive. "BathynomOS Paper" is then in KUAL, with all that is told of KUAL below, and among the books where the jailbreak opens scripts from there. It shows the comics and novels of the `books` folder, and those of a Komga, Kavita, Jellyfin or OPDS server. To remove it, first take back what follows and sign out of the servers that Paper reaches through Tailscale, then choose "Undo the updates of Paper" in KUAL, which removes what is out of the drive, and delete `extensions/bathynomos-paper` and `documents/bathynomos-paper.sh`. Delete `WIFI_NO_NET_PROBE` too for the Wi-Fi to ask a page of Amazon again after each connection ([ADR 0005](../../docs/adr/0005-the-wifi-of-the-system-without-its-maker.md)).

## Update it

"Update", under "System" in the settings of Paper, finds the new versions and installs them over Wi-Fi. The last one comes back by itself if the new one does not start. A package can also be copied over the last one with a computer, and is then the one that opens. "Undo the updates of Paper", in KUAL, removes what was fetched. [ADR 0007](../../docs/adr/0007-updates-beside-the-version-that-runs.md) tells how.

## Copy books with a cable

A computer sees the Kindle as a drive, also while Paper is open. Copy the books to `books`, then eject the drive: Paper comes back where it was. A Kindle with a code, or that computers do not see as a drive, only shows its books once Paper is left. [ADR 0008](../../docs/adr/0008-the-drive-goes-to-the-computer.md) tells how.

## Open it as the Kindle starts

> [!WARNING]
> Little tried yet. This adds a file to its system, and a Kindle that does not start may be impossible to repair.

"Open Paper as the Kindle starts", in KUAL, installs it, and "Stop opening Paper as the Kindle starts" takes everything back. After a new package, choose the first one again. The usual interface of the Kindle then waits for the end of Paper, whether it is left or fails. It starts alone after two starts where Paper never answered, on a Kindle with a code, and for as long as the drive has a file named `paper-off`. [ADR 0009](../../docs/adr/0009-started-in-place-of-the-interface-of-the-maker.md) tells how.

## Build

```sh
kindle/package/dependencies.sh target/kindle/fbink
kindle/package/package.sh target/kindle/fbink target/kindle/bathynomos-paper-kindle.zip
kindle/package/check.sh target/kindle/bathynomos-paper-kindle.zip
kindle/package/check-startup.sh   # needs Docker, and no package
```

It needs [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild), Zig and `zip`, with the target `armv7-unknown-linux-musleabihf`, and `qemu-user-static` to check. `extension/start.sh` takes the screen from the system of the Kindle, and gives it back when Paper ends. The log of the last run is in `extensions/bathynomos-paper/log.txt`.
