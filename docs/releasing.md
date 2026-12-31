# Releasing Paper

1. In a pull request, set the version in `Cargo.toml`, and tell what readers notice in `changelog/en.md` and `changelog/fr.md`, under `### Paper`: an e-reader shows it before it updates.
2. Once it is on `main`, start the `Release` workflow there. It runs the tests, signs the package and publishes the release, which e-readers find from then on.

The package is there twice, with the number of the version in its name and without: Paper finds the next version by the first since 0.13, and by the second before.

A release is never replaced: another version corrects it.

## The key

An e-reader only installs what is signed with the private key of `kindle/package/release.pub` ([ADR 0007](adr/0007-updates-beside-the-version-that-runs.md)). It is the secret `RELEASE_KEY` of the environment `release` of the repository, which only the branch `main` may use, and nowhere else but in the backup of the project owner: whoever has it can put programs on every e-reader with Paper.

It was made so:

```sh
openssl genpkey -algorithm ed25519 -out key.pem
openssl pkey -in key.pem -pubout -outform DER | tail --bytes 32 > kindle/package/release.pub
```

With another key, the e-readers of before do not accept the next version: a computer has to copy it to them.
