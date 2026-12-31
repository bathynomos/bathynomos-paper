# 0006: Tailscale, as its makers give it

Status: accepted (2026-12-30).

## Context
A server at home has another address, for when the reader is elsewhere: the core of Reader goes from one to the other. That address is often one of [Tailscale](https://tailscale.com), which phones and computers have as an application. An e-reader has none, and the kernel of its maker may lack what a VPN needs.

## Decision
- **The program of its makers is used**, for 32-bit ARM, and nothing of it is in the package. Paper fetches it from `pkgs.tailscale.com` when the reader first gives an address that is within Tailscale, and only keeps the one whose sum is written in the code.
- **It runs without a part in the kernel** (`--tun=userspace-networking`): only what is sent to its proxy, which this device alone can ask, goes through it. Nothing comes in (`ShieldsUp`): the other devices of the reader do not reach this one.
- **It runs only when needed**: the core opens it when the server does not answer at home, and lets it go when it does. It also ends with the network, with Paper, and after two to three minutes with nothing going through it, unless the reader is giving an address or signing in: open, it wakes the processor several times a second.
- **The reader lets the device in from their phone**: the page that Tailscale asks to open is on the screen, as a code. That happens only while they give an address, or sign in.
- **The reader names the device**, on the page of a server that it leads to. The name is told each time that Tailscale opens, and at once when it changes, without letting the device in again. What it takes for a name is what Tailscale makes of it: small letters, digits and hyphens.
- **Its makers are told nothing of what it does** (`--no-logs-no-support`).
- **It is put where programs can run**, which each maker's part of Paper tells. On a Kindle, that is `/var/local/bathynomos-paper-fetched`, apart from the programs of the start, which are replaced as a whole: the drive of the books refuses programs, and is shown to computers, when what Tailscale keeps opens the network of the reader. All of it is removed with the last server that needs it, and what it keeps goes from one version to the next.

## Alternatives rejected
- **To build a smaller one:** half the size, but a program to build again and to answer for at each of its versions.
- **WireGuard alone:** it needs an address that is open to all at home, and keys to copy by hand.
- **To have it in the package:** 38 MB for those who do not use it.

## Consequences
- A new version of Tailscale comes with a new version of Paper, which fetches it at the next need.
- The keys of Tailscale end after a time, unless their owner says otherwise. The page of the server then says that this device is not known any more, and giving the address again asks for a new one.
- Tailscale adds a number to a name that another device has, and a name given on tailscale.com wins over that of the reader until its owner gives it up there. Paper shows the one that was asked for.
- The device stays in the list of the reader's own on tailscale.com until they take it out.
- The reader can start with either address of a server, and add the other once they are on that side. What is kept of the server is named after the first one.
- A catalogue (OPDS) is not reached through Tailscale: it is full of its own addresses, which only lead somewhere at home.

## What was tried
In [eink-emulator](https://github.com/katadelos/eink-emulator), with a control server of our own, [Headscale](https://github.com/juanfont/headscale): letting the device in, reading a comic from elsewhere, a server that comes back home or goes silent between two pages, a network that is cut, Paper that is killed. It takes about 33 MB of memory. Unverified: its effect on a real battery, a real sleep, and a device without the room for it, where a fetch fails and removes what it wrote.
