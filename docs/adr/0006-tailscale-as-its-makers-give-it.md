# 0006: Tailscale, as its makers give it

Status: accepted (2026-12-30).

## Context
A server at home has a second address, for when the reader is elsewhere: the core of Reader goes from one to the other. That address is often one of [Tailscale](https://tailscale.com), which phones and computers have as an application. An e-reader has none, and the kernel of its maker may lack what a VPN needs.

## Decision
- **The program of its makers is used**, for 32-bit ARM, and nothing of it is in the package. Paper fetches it from `pkgs.tailscale.com` when the reader first gives an address that is within Tailscale, and only keeps the one whose sum is written in the code.
- **It runs without a part in the kernel** (`--tun=userspace-networking`): only what Paper sends to its proxy goes through it. The rest of the device does not see that network.
- **It runs only when needed**: the core opens it when the server does not answer at home, and lets it go when it does. It also ends with the network, and with Paper.
- **The reader lets the device in from their phone**: the page that Tailscale asks to open is on the screen, as a code. That happens only while they wait for the address that they just gave.
- **Its makers are told nothing of what it does** (`--no-logs-no-support`).
- **It is put where programs can run**, which each maker's part of Paper tells. On a Kindle, that is `/var/local/bathynomos-paper`: the drive of the books refuses programs, and is shown to computers, when what Tailscale keeps opens the network of the reader. It is removed with the last server that needs it.

## Alternatives rejected
- **To build a smaller one:** half the size, but a program to build again and to answer for at each of its versions.
- **WireGuard alone:** it needs an address that is open to all at home, and keys to copy by hand.
- **To have it in the package:** 38 MB for those who do not use it.

## Consequences
- A new version of Tailscale comes with a new version of Paper, which fetches it at the next need.
- The device stays in the list of the reader's own on tailscale.com until they take it out.
- A server is first signed in to at home: an address of Tailscale can only be its second one.

## What was tried
In [eink-emulator](https://github.com/katadelos/eink-emulator), with a control server of our own, [Headscale](https://github.com/juanfont/headscale): letting the device in, reading a comic from elsewhere, a server that comes back home or goes silent between two pages, a network that is cut, Paper that is killed. It takes about 33 MB of memory. Its effect on a real battery was not measured, nor a real sleep.
