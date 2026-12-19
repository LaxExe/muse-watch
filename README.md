# Muse Watch

A hobby project, not made or endorsed by Meta, CMF, Nothing or FMC. It needs unofficial watch firmware that can brick the watch.

Watch app for the CMF Watch Pro 2: speak a task for Muse.

watch > FMC Companion on the iPhone > your own Cloudflare Worker (speech to text) > Gmail > Muse > notification

[INSTALL.md](INSTALL.md) sets it up. [PROTOCOL.md](PROTOCOL.md) is what the watch and the service say to each other.

- `./setup` fetches the watch SDK and FMC Companion's code, once after cloning.
- `./deploy` puts the service online and builds `muse-watch.wp2app` for it.
- `./sim` opens the watch app in a window on this Mac. Mouse is touch, Esc is the crown.

In `src/`: `logic.rs` is the behaviour, `view.rs` the screens, `voice.rs` the recording, `net.rs` the web requests,
`sound.rs` the start and stop sounds, `reader.rs` Muse's full messages, `main.rs` the watch loop. `worker/` is the service.

Tests:

- `cargo test --target aarch64-apple-darwin`
- `cd worker && npm ci && npm test` runs the service locally with a pretend Gmail and pretend speech recognition
- `swift build --package-path test/phone`, then `test/chain NAME ok 'SIMULATOR SCRIPT'`: the watch app, FMC Companion's own
  request code and the local service together

The branch `own-iphone-app` has the earlier version with its own iPhone app, which needs Xcode.
