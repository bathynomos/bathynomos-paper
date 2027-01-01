<div align="center">

# BathynomOS Paper

**An e-reader that is only yours, and only for reading.**

[Build](#build) · [How it works](docs/architecture.md)

</div>

BathynomOS Paper takes the place of the interface of an e-reader. It opens your comics and your novels (CBZ, CBR, PDF, EPUB) from its own memory or from your Komga, Kavita, Jellyfin, Audiobookshelf or OPDS server, without a store and without an account.

It runs above the system that the maker installed: the kernel, the boot loader and the maker's own files stay as they are, and leaving brings the usual interface back.

> [!WARNING]
> **Paper works on the Kindle Paperwhite 5 (11th generation, 2021), jailbroken.** It is the only model it was tried on for real. The [others below](#devices) were only tried in an emulator, a program on a computer that imitates the Kindle: Paper may not work on the real one, and you install it there at your own risk. If your model is not listed, do not install Paper.

Paper is in development. Its [releases](https://github.com/bathynomos/bathynomos-paper/releases) hold the package, which [kindle/package](kindle/package/README.md) tells how to install.

## Devices

On a real device:

| Model | Firmware | What was tried |
| --- | --- | --- |
| Kindle Paperwhite 5 (11th generation, 2021) | 5.14.2 | Novels, comics, light, sleep, Wi-Fi, Bluetooth headphones, USB cable, updates, [opening as the Kindle starts](kindle/package/README.md#open-it-as-the-kindle-starts) |

In an [emulator](https://github.com/katadelos/eink-emulator) that runs the firmware of the model, where Paper opened, turned the pages of a novel and of a comic, set the light if there is one, slept, woke, and gave the interface of the Kindle back:

| Model | Firmware | Besides |
| --- | --- | --- |
| Kindle (7th generation, 2014) | 5.12.2.2 | |
| Kindle (8th generation, 2016) | 5.16.2.1.1 | |
| Kindle (10th generation, 2019) | 5.18.1.1.1 | |
| Kindle (11th generation, 2022) | 5.19.2.0.1 | |
| Kindle (2024) | 5.20.3.0.2 | |
| Kindle Paperwhite 2 (6th generation, 2013) | 5.12.2.2 | |
| Kindle Paperwhite 3 (7th generation, 2015) | 5.16.2.1.1 | |
| Kindle Paperwhite 4 (10th generation, 2018) | 5.18.1.1.1 | |
| Kindle Paperwhite 5 (11th generation, 2021) | 5.19.2 | |
| Kindle Paperwhite 6 (12th generation, 2024) | 5.20.3.0.2 | |
| Kindle Voyage (2014) | 5.13.6 | Page buttons |
| Kindle Oasis 1 (8th generation, 2016) | 5.16.2.1.1 | Page buttons |
| Kindle Oasis 2 (9th generation, 2017) | 5.16.2.1.1 | Page buttons, also held upside down |
| Kindle Oasis 3 (10th generation, 2019) | 5.18.2.1.1 | Page buttons |
| Kindle Colorsoft (2024) | 5.20.3.0.2 | In shades of grey |
| Kindle Scribe 1 (2022) | 5.20.3.0.2 | Without the pen |
| Kindle Scribe 2 (2024) | 5.20.3.0.2 | Without the pen |

An emulator proves neither the screen, nor the battery, nor the radios of a real device, and says nothing of other firmware of the same model. On the models that were only tried there, do not [open Paper as the Kindle starts](kindle/package/README.md#open-it-as-the-kindle-starts) yet.

What is particular to the Kindle is kept apart, so that e-readers of other makers can follow ([ADR 0002](docs/adr/0002-one-crate-for-each-maker.md)).

## Build

[kindle/package](kindle/package/README.md) tells how to build the package for a Kindle. Before changing the code, read the [working rules](AGENTS.md).

## Licence

Paper is free software under the [GPL-3.0-or-later](LICENSE). Third-party parts keep their own licences, recorded in [REUSE.toml](REUSE.toml). It belongs to [BathynomOS](https://github.com/bathynomos/bathynomos), and reads books with the core of its [Reader](https://github.com/bathynomos/bathynomos/tree/main/media/bathynomos-reader-core).

It is an independent project, not affiliated with any maker of e-readers. Kindle is a trademark of Amazon.com, Inc. or its affiliates.
