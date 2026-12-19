# Muse Watch

Watch app for the CMF Watch Pro 2: speak a task for Muse.

- `./setup` fetches the watch SDK, once after cloning.
- `./sim` opens it in a window on this Mac. Mouse is touch, Esc is the crown.
- `cargo test --target aarch64-apple-darwin` runs the tests.
- `./build` makes `target/muse-watch.wp2app` for the watch. It installs nothing.

`src/logic.rs` is the behaviour, `src/view.rs` the screens, `src/voice.rs` the recording, `src/sound.rs` the start and
stop sounds, `src/reader.rs` Muse's full
messages, `src/main.rs` the watch
loop. `ios/` is the iPhone app: `Kit` has everything that needs no iPhone (tested with `ios/test`), `App` the screens,
Bluetooth and speech. [INSTALL.md](INSTALL.md) puts both on your devices. Both sides speak [PROTOCOL.md](PROTOCOL.md). The SDK sits in `.sdk/` (fmctools/cmf-watch-sdk at
`3d9de65`).
