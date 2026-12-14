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

## Updating Vayu from my development machine

I commit the version I want to run, then run this from the project root when it's safe to lose any waiting messages and receipts.

```zsh
tools/relay/update.sh
```

The [update script](/tools/relay/update.sh) sends the source from my local `HEAD` over SSH to `pi`. Uncommitted edits stay on my machine. The Pi [builds the relay](/tools/relay/deploy.sh) while the old one is still running. If the executable and unit are identical, it skips the restart.

The script checks for connected clients before switching over. An offline recipient might still have messages waiting, so an idle connection list doesn't mean the queue is empty.

I keep the previous executable and service file together in `~/.local/state/vayu-backups`. If the new process fails to listen on `127.0.0.1:7000`, the script restores the previous files and restarts the relay. This can't recover the queue. Tor stays running throughout. I use the challenge check above to test the whole route afterwards.

## First installation

I build on the Pi using the project's Rust toolchain. These commands assume a checkout and a trusted native Tor executable. The Pi only needs the `vayud` binary. I can build it without SQLCipher.

```sh
cargo build --manifest-path Vayu/Cargo.toml --locked --release --no-default-features --bin vayud
tools/relay/install.sh Vayu/target/release/vayud "$(command -v tor)"
```

The installer copies the executables into `~/.local/opt/vayu-relay` and enables user services at boot. If libevent is missing, I supply the full path to `libevent-2.1.so.7` as the third argument. I used Tor 0.4.9.18 and libevent 2.1.12 from signed [Tor Project](https://support.torproject.org/little-t-tor/getting-started/installing/) and Ubuntu package indexes. I need to update these copies myself.

On my Pi, I keep the Rust toolchain, Cargo cache and build output under `~/.cache/vayu-build`. The update script can also use a normal Cargo installation. I need a C compiler because one of the dependencies builds its own copy of SQLite.

To replace Tor as well, I arrange downtime and stop both services with `systemctl --user stop vayu-onion vayu-relay` on the Pi before running the installer again.

I keep `~/.local/share/vayu-relay/onion` private and in place across updates. Losing the key changes the service address. Only the `hostname` file is needed by clients.
