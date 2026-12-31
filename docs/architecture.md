# How Paper is made

| Directory | What it holds | What it knows |
|---|---|---|
| `ink/` | Drawing for electronic ink, and what a finger means | Pixels |
| `paper/` | The screens, the words, and what each touch does | `device::Device`, a device whatever its maker |
| `sound/` | What is in a file that is listened to: its samples, its tags, its chapters | The formats |
| `kindle/` | A Kindle: its screen, finger, light, battery, Wi-Fi, Bluetooth, cable and sleep; the program, and its package | The system of a Kindle |
| `xtask/` | Developer tasks | |

The books, the servers, the downloads and the place in each book are the work of `bathynomos-reader-core`, which the applications for phones and for BathynomOS have too. A server so finds the same place on all of them. When one is only reached through Tailscale, `paper::tailscale` brings the way ([ADR 0006](adr/0006-tailscale-as-its-makers-give-it.md)).

A newer version of Paper is fetched by `paper::update`, for the package that each maker's crate describes, and what starts Paper chooses the version that runs ([ADR 0007](adr/0007-updates-beside-the-version-that-runs.md)). What starts Paper also lends the drive of the books to a computer ([ADR 0008](adr/0008-the-drive-goes-to-the-computer.md)).

What is listened to is played by `paper::audio`, whatever is on the screen, and goes out by `player::Output`, which each maker's crate has ([ADR 0011](adr/0011-paper-decodes-what-is-listened-to.md)). The chapters, the places, the timer, the servers and the downloads are those of `bathynomos-audio-core`, shared with the application for phones ([ADR 0012](adr/0012-what-is-listened-to-from-a-server.md)).

`kindle` opens the device, gives it to `paper::app::App`, and tells it what happens (a touch, the charger, sleep) through a channel. The application draws a whole picture of the screen at each change, and only shows the area that differs from the last, unless the ink is to be cleaned.

What the screens have in common is in [How the screens are made](design.md).

## To add a maker

1. Write a crate that implements `Device`, and has the `main` that opens it.
2. Give it a package of its own, which lends the screen and gives it back.
3. Add both to `CI`.

If something that `paper` has to know differs on that device, it becomes a value that `Device` tells, never a test on a name.
