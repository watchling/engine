# Watchling engine

Everything of Watchling that runs. One Rust workspace of small crates. The plan and the specs are in the [workspace](https://github.com/watchling/workspace).

So far: which devices are on your network, which doors they leave open, what your router lets in, and what waits for calls on this computer. Nothing is sent before you say yes, and nothing ever leaves your network.

| Crate | Holds |
|---|---|
| `watchling` | The service in the background, and the command line |
| `crates/app` | `watchling-app`, the window (GPUI) |
| `crates/network` | Finds devices, open doors and forwarded ports |
| `crates/event` | What we see, in one format |
| `crates/link` | How the app and the command line talk to the service, inside the machine |

## Try it

```bash
cargo run -- serve            # watches, until you stop it
```

```bash
cargo run -- allow            # in a second terminal: asks, and then looks around
```

```bash
cargo run -- devices
```

`cargo run -- stop` ends it. So does "Stop watching" in the app. Closing the window doesn't.

With the window, on a Mac (the first time takes some minutes, because of GPUI):

```bash
scripts/make_mac_app.sh && open target/Watchling.app   # sees other devices only with a signature from Apple, see the script
```

On Linux and Windows: `cargo build -p app -p watchling`, then start `watchling-app`. Both programs have to be in the same folder. Linux needs the packages that GPUI needs. On Windows, the tests pass and the service runs. Nobody has looked at the app there yet.

Everything that Watchling remembers is in one folder: `~/Library/Application Support/Watchling` on a Mac, `~/.local/state/watchling` on Linux, `%LOCALAPPDATA%\\Watchling` on Windows. `WATCHLING_HOME` changes it.

## Checks

```bash
cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && scripts/check_crates.py
```

`scripts/simulated_network.sh` puts Watchling into a home with 44 devices, some of them hostile. It needs Docker, and takes a bit more than a minute.

After each push, GitHub runs the tests on Windows (`.github/workflows/windows.yml`), and starts the service there.

No licence has been chosen yet.
