# AGENTS.md

Working rules for agents and humans. Those of [BathynomOS](https://github.com/bathynomos/bathynomos/blob/main/AGENTS.md) apply, except that a finger alone, and not a controller, is enough for everything; these are specific to this repository.

- A pull request names its issue and ticks its list, as [there](https://github.com/bathynomos/bathynomos/blob/main/AGENTS.md#conventions). Most of the issues of the [roadmap](https://github.com/bathynomos/bathynomos/issues/540) are in the repository of BathynomOS: `Part of bathynomos/bathynomos#N`.
- **A device always comes back.** The kernel, the boot loader, the recovery and the files of the maker are never changed. Whatever happens to Paper, its end gives the screen back to the interface of the maker ([ADR 0009](docs/adr/0009-started-in-place-of-the-interface-of-the-maker.md)). A change to what starts it is played by `kindle/package/check-startup.sh`.
- **What only one maker's devices know is in the crate of that maker**, behind `paper/src/device.rs` ([ADR 0002](docs/adr/0002-one-crate-for-each-maker.md)). `paper/` and `ink/` never name a maker nor ask which device they are on.
- What reading does is in `bathynomos-reader-core`, in [the repository of BathynomOS](https://github.com/bathynomos/bathynomos/tree/main/media/bathynomos-reader-core), pinned by revision in `Cargo.toml` ([ADR 0001](docs/adr/0001-apart-from-the-applications.md)). A fault of it is repaired there.
- The words are those of the [interface of the applications](https://github.com/bathynomos/bathynomos-apps/blob/main/docs/interface.md). The screens follow [docs/design.md](docs/design.md).
- Books are never written to.
- What was only read in code or in a report, and not seen on a device, is marked "unverified".

## Verification

```sh
reuse lint
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo deny check
```

[kindle/package](kindle/package/README.md) builds and checks the package for a Kindle. `CI` runs all of this on every pull request, except for the security advisories, which it reads every week.
