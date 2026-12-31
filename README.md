<div align="center">

# BathynomOS Paper

**An e-reader that is only yours, and only for reading.**

[Build](#build) · [How it works](docs/architecture.md)

</div>

BathynomOS Paper takes the place of the interface of an e-reader. It opens your comics and your novels (CBZ, CBR, PDF, EPUB) from its own memory or from your Komga, Kavita, Jellyfin or OPDS server, without a store and without an account.

It runs above the system that the maker installed: the kernel, the boot loader and the maker's own files stay as they are, and leaving brings the usual interface back.

> [!WARNING]
> **Paper works on the Kindle Paperwhite 5 (11th generation, 2021), jailbroken.** It is the only model it was tried on. Others are on their way: until yours is in the [table below](#devices), do not install Paper on it.

Paper is in development. Its [releases](https://github.com/bathynomos/bathynomos-paper/releases) hold the package, which [kindle/package](kindle/package/README.md) tells how to install.

## Devices

| Model | Firmware | Tried on | What was tried |
| --- | --- | --- | --- |
| Kindle Paperwhite 5 (11th generation, 2021) | 5.14.2 | A real device | Novels, comics, light, sleep, Wi-Fi, Bluetooth headphones, USB cable, updates, [opening as the Kindle starts](kindle/package/README.md#open-it-as-the-kindle-starts) |
| Kindle Paperwhite 5 (11th generation, 2021) | 5.19.2 | An emulator | Opening, sleep, leaving |

An emulator runs the firmware of the model, but proves neither its screen, nor its battery, nor its radio.

What is particular to the Kindle is kept apart, so that e-readers of other makers can follow ([ADR 0002](docs/adr/0002-one-crate-for-each-maker.md)).

## Build

[kindle/package](kindle/package/README.md) tells how to build the package for a Kindle. Before changing the code, read the [working rules](AGENTS.md).

## Licence

Paper is free software under the [GPL-3.0-or-later](LICENSE). Third-party parts keep their own licences, recorded in [REUSE.toml](REUSE.toml). It belongs to [BathynomOS](https://github.com/bathynomos/bathynomos), and reads books with the core of its [Reader](https://github.com/bathynomos/bathynomos-apps/blob/main/reader/README.md).

It is an independent project, not affiliated with any maker of e-readers. Kindle is a trademark of Amazon.com, Inc. or its affiliates.
