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

## Building on the Pi

I connect with `ssh pi`. I only need to clone the repository once. I'm using `dev` while I work on remote messaging.

```zsh
git clone --depth 1 --single-branch --branch dev https://github.com/Mahkrab/NEA.git ~/build/NEA
```

For later updates I fetch the latest commit on the Pi and check which version I'm about to build.

```zsh
cd ~/build/NEA
git pull --ff-only
git log -1 --oneline
```

I keep the Pi's Rust toolchain and build files under `~/.cache/vayu-build`. From the repository root I build just the relay. It doesn't open client profiles, so I can leave SQLCipher out.

```zsh
export CARGO_HOME="$HOME/.cache/vayu-build/cargo"
export RUSTUP_HOME="$HOME/.cache/vayu-build/rustup"
export CARGO_TARGET_DIR="$HOME/.cache/vayu-build/target"
"$CARGO_HOME/bin/cargo" build --locked --release --no-default-features --bin vayud --manifest-path Vayu/Cargo.toml
"$CARGO_TARGET_DIR/release/vayud" --help
```

## Replacing the running relay

I can build while the relay is running. If the two files are identical, I leave it running. This command prints nothing when they match.

```zsh
cd ~/.local/opt/vayu-relay
cmp "$CARGO_TARGET_DIR/release/vayud" vayud
```

**Restarting the relay clears waiting messages and receipts.** Even when nobody is connected, someone could have messages waiting. Once I've arranged downtime, I keep a copy of the working executable and replace it.

```zsh
cp -p vayud vayud.previous &&
  install -m 700 "$CARGO_TARGET_DIR/release/vayud" vayud.new &&
  mv vayud.new vayud &&
  systemctl --user restart vayu-relay
```

I repeat the checks at the top of this page. If the new relay fails, I can restore the previous one from the same directory with `mv vayud.previous vayud && systemctl --user restart vayu-relay`.

The [relay service](/tools/relay/vayu-relay.service) and [Tor service](/tools/relay/vayu-onion.service) are already installed under `~/.config/systemd/user`. Updating the relay alone leaves Tor running. I keep the onion identity in `~/.local/share/vayu-relay/onion` private and separate from the checkout.
