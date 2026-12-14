# Running the Pi relay

I use two systemd user services. I can check them from my development machine without printing the onion address or any keys.

```zsh
ssh pi 'systemctl --user is-active vayu-relay vayu-onion'
ssh pi 'ss -lntp "sport = :7000"'
```

I expect both services to be active and Vayu to listen only on `127.0.0.1:7000`. With a separate Tor client running locally, I can [check the login challenge](/Vayu/tests/onion.py).

```zsh
ssh pi 'cat ~/.local/share/vayu-relay/onion/hostname' | uv run Vayu/tests/onion.py
```

## Installing or updating

I build on the Pi using the project's Rust toolchain. These commands assume a checkout and a trusted native Tor executable. The Pi only needs the `vayud` binary. I can build it without SQLCipher.

```sh
cargo build --manifest-path Vayu/Cargo.toml --locked --release --no-default-features --bin vayud
tools/relay/install.sh Vayu/target/release/vayud "$(command -v tor)"
```

The installer copies the executables into `~/.local/opt/vayu-relay` and enables user services at boot. If libevent is missing, I supply the full path to `libevent-2.1.so.7` as the third argument. I used Tor 0.4.9.18 and libevent 2.1.12 from signed [Tor Project](https://support.torproject.org/little-t-tor/getting-started/installing/) and Ubuntu package indexes. I need to update these copies myself.

The original service ran `vayu relay`. The new unit starts `vayud` directly. I can check which is running with `systemctl --user show vayu-relay -p ExecStart`.

For an update I first arrange downtime. Stopping Vayu clears the queue and saved receipts. The installer refuses to replace running services. I stop them with `systemctl --user stop vayu-onion vayu-relay` on the Pi before installing the new copies.

I keep `~/.local/share/vayu-relay/onion` private and in place across updates. Losing the key changes the service address. Only the `hostname` file is needed by clients.
