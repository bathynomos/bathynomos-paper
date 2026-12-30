# Package for a Kindle

For a jailbroken Kindle with a touch screen and firmware 5.12.4 or later. One archive, `bathynomos-paper-kindle.zip`, holds static programs, so that the libraries of the firmware do not matter.

To install it, extract the archive at the root of the Kindle's drive. BathynomOS Paper is then in KUAL, and among the books where the jailbreak opens scripts from there. It shows the comics and novels of the `books` folder, and those of a Komga, Kavita, Jellyfin or OPDS server. To remove it, first take back what follows and sign out of the servers that Paper reaches through Tailscale, then delete `extensions/bathynomos-paper` and `documents/bathynomos-paper.sh`. If Paper was updated over Wi-Fi, first choose "Go back to the copied version of Paper" in KUAL: the versions that it fetched are out of the drive. Delete `WIFI_NO_NET_PROBE` too for the Wi-Fi to ask a page of Amazon again after each connection ([ADR 0005](../../docs/adr/0005-the-wifi-of-the-system-without-its-maker.md)).

## Update it

"Update", in the settings of Paper, finds the new versions and installs them over Wi-Fi. The last one comes back by itself if the new one does not start. A package can also be copied over the last one with a computer, and is then the one that opens. "Go back to the copied version of Paper", in KUAL, removes what was fetched. [ADR 0007](../../docs/adr/0007-updates-beside-the-version-that-runs.md) tells how.

## Copy books with a cable

While Paper is open, a computer sees the Kindle as it sees a phone, and the books that it copies to `books` appear within seconds. Windows and most Linux desktops know how; a Mac needs an application for it. This is for the models whose own system shows a drive, without a code to unlock them: the others have their usual transfer once Paper is left. [ADR 0004](../../docs/adr/0004-the-drive-is-shown-as-that-of-a-phone.md) tells how.

## Open it as the Kindle starts

> [!WARNING]
> Only tried in an emulator yet. This adds a file to its system, and a Kindle that does not start may be impossible to repair.

"Open Paper as the Kindle starts", in KUAL, installs it, and "No longer open Paper as the Kindle starts" takes everything back. After a new package, choose the first one again. The Kindle goes back to its usual interface when Paper is left, after two starts where Paper never answered, and for as long as the drive has a file named `paper-off`. [ADR 0003](../../docs/adr/0003-opened-above-the-interface-of-the-maker.md) tells how.

## Build

```sh
kindle/package/dependencies.sh target/kindle/fbink
kindle/package/package.sh target/kindle/fbink target/kindle/bathynomos-paper-kindle.zip
kindle/package/check.sh target/kindle/bathynomos-paper-kindle.zip
kindle/package/check-startup.sh   # needs Docker, and no package
```

It needs [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild), Zig and `zip`, with the target `armv7-unknown-linux-musleabihf`, and `qemu-user-static` to check. `extension/start.sh` takes the screen from the system of the Kindle, and gives it back when Paper ends. The log of the last run is in `extensions/bathynomos-paper/log.txt`.
