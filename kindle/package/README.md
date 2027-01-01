# Package for a Kindle

> [!WARNING]
> Paper works on a jailbroken **Kindle Paperwhite 5 (11th generation, 2021)**, the one model it was tried on for real. The [tables of devices](../../README.md#devices) tell with which firmware, and which others were only tried in an emulator, where nothing proves that Paper works on the real one. If your model is not listed, do not install Paper.

One archive, `bathynomos-paper-kindle.zip`, holds static programs, so that the libraries of the firmware do not matter.

To install it, extract the archive at the root of the Kindle's drive. "BathynomOS Paper" is then in KUAL, with all that is told of KUAL below, and among the books where the jailbreak opens scripts from there. It shows the comics and novels of the `books` folder, and those of a Komga, Kavita, Jellyfin or OPDS server.

## Remove it

"Uninstall Paper", under "System" in the settings of Paper, takes back all that Paper put on the Kindle, with its settings, the places in the books and the downloads, then restarts it. The files that you copied stay.

If Paper does not open any more, copy the package again and uninstall it from there. Otherwise, choose "Stop opening Paper as the Kindle starts" and "Undo the updates of Paper" in KUAL, then delete `extensions/bathynomos-paper` and `documents/bathynomos-paper.sh`. What Tailscale keeps stays in the system: remove the Kindle from your network on its website. Delete `WIFI_NO_NET_PROBE` too for the Wi-Fi to ask a page of Amazon again after each connection ([ADR 0005](../../docs/adr/0005-the-wifi-of-the-system-without-its-maker.md)).

## Update it

"Update", under "System" in the settings of Paper, finds the new versions and installs them over Wi-Fi. The last one comes back by itself if the new one does not start. A package can also be copied over the last one with a computer, and is then the one that opens. The same page goes back to the version before. "Undo the updates of Paper", in KUAL, removes the versions that were fetched. [ADR 0007](../../docs/adr/0007-updates-beside-the-version-that-runs.md) tells how.

## Copy books with a cable

This was only tried on a Paperwhite 5. A computer sees the Kindle as a drive, also while Paper is open. Copy the books to `books`, then eject the drive: Paper comes back where it was. A Kindle with a code, that computers do not see as a drive, or whose system has too little room for a copy of Paper (Paperwhite 2 and 3, Voyage, Oasis, Kindles of 2014, 2016 and 2019), only shows its books once Paper is left. [ADR 0008](../../docs/adr/0008-the-drive-goes-to-the-computer.md) tells how.

## Open it as the Kindle starts

> [!WARNING]
> Little tried yet, and only on a Paperwhite 5. This adds a file to its system, and a Kindle that does not start may be impossible to repair.

"Open Paper as the e-reader starts", under "System" in the settings of Paper, installs it or takes it back, as two lines of KUAL do. After a package copied with a computer, turn it off and on again. The usual interface of the Kindle then waits for the end of Paper, whether it is left or fails. It starts alone after two starts where Paper never answered, on a Kindle with a code, and for as long as the drive has a file named `paper-off`. [ADR 0009](../../docs/adr/0009-started-in-place-of-the-interface-of-the-maker.md) tells how.

## Build

```sh
kindle/package/dependencies.sh target/kindle/dependencies
kindle/package/package.sh target/kindle/dependencies target/kindle/bathynomos-paper-kindle.zip
kindle/package/check.sh target/kindle/bathynomos-paper-kindle.zip
kindle/package/check-startup.sh   # needs Docker, and no package
```

It needs `make`, [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild), Zig and `zip`, with the target `armv7-unknown-linux-musleabihf`, and `qemu-user-static` to check. `extension/start.sh` takes the screen from the system of the Kindle, and gives it back when Paper ends. The log of the last run is in `extensions/bathynomos-paper/log.txt`.
