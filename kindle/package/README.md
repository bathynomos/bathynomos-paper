# Package for a Kindle

For a jailbroken Kindle with a touch screen and firmware 5.12.4 or later. One archive, `bathynomos-paper-kindle.zip`, holds static programs, so that the libraries of the firmware do not matter.

To install it, extract the archive at the root of the Kindle's drive. BathynomOS Paper is then in KUAL, and among the books where the jailbreak opens scripts from there. It shows the comics and novels of the `books` folder, and those of a Komga, Kavita, Jellyfin or OPDS server. To remove it, delete `extensions/bathynomos-paper` and `documents/bathynomos-paper.sh`.

```sh
kindle/package/dependencies.sh target/kindle/fbink
kindle/package/package.sh target/kindle/fbink target/kindle/bathynomos-paper-kindle.zip
kindle/package/check.sh target/kindle/bathynomos-paper-kindle.zip
```

It needs [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild), Zig and `zip`, with the target `armv7-unknown-linux-musleabihf`, and `qemu-user-static` to check. `extension/start.sh` takes the screen from the system of the Kindle, and gives it back when Paper ends. The log of the last run is in `extensions/bathynomos-paper/log.txt`.
