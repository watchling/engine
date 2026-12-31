# Watchling engine: Claude instructions

The plan, the specs and the rules for the code are in the workspace around this repo (`../CLAUDE.md`, `../docs/`).

- **Before a commit:** the three checks in the README. After a change in `crates/network` or `watchling/src/service.rs`, also `scripts/simulated_network.sh`.
- **Never look around in a real network to test something.** Use the simulated one. Only a person says yes, in the app or with `watchling allow`.
- **Every sentence that a user reads** from the service is in `watchling/src/say.rs`. Labels of buttons are in `crates/app/src/view.rs`.
- **In the app, every text is written with `text!` or has a role.** If not, a screen reader doesn't get it. The test in `view.rs` goes through the app with the keyboard.
- **Everything that a device says is a lie until checked:** `event::Words` for text, `Network::has` before we send, limits in size and time for every answer.
- **A new outside library** needs a line in `ci/crate-architecture.toml`.
