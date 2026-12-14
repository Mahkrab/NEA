# Milestone 4 development

## Phase 1: running the relay on my Pi

I wanted to be able to close my terminal and still have somewhere for Watson to collect his messages. I built Vayu on the Pi from the `milestone-03` tag. The relay doesn't open client profiles, so I could leave SQLCipher out of this build.

I [set up two services](/tools/relay/README.md) to start with the Pi and stay running when I log out. I used [Tor's onion service settings](https://community.torproject.org/onion-services/setup/) to send incoming connections to the socket Vayu already uses.

```text
HiddenServicePort 7000 127.0.0.1:7000
```

### What I checked

I logged back in and checked the listening sockets. Vayu was only listening on `127.0.0.1:7000`. From my other machine I used [a small test](/Vayu/tests/onion.py) to connect twice through Tor. Both times I received Vayu's 32-byte login challenge and the two challenges were different.

I restarted Tor on the Pi. The onion address stayed the same and the relay kept running. Although Tor reported it had finished starting up, my first three attempts with the original Tor client failed. A fresh Tor client reached the same address and received both challenges. The original client also succeeded on my next attempt, about three minutes after the restart. I hadn't changed the address or restarted Vayu.

I tried the same check after upgrading the Pi to Ubuntu 26.04.1 LTS and rebooting it. Both services started on their own and I received two different challenges at the same onion address. The address survives a reboot, but the messages waiting in memory don't.

With Tor listening locally on port 9050, I can repeat the check from the project root. I only need the public hostname from the Pi.

```zsh
ssh pi 'cat ~/.local/share/vayu-relay/onion/hostname' | uv run Vayu/tests/onion.py
```

I stopped at the challenge, before either client had to prove ownership of a mailbox. Next I'll connect the Rust clients and exchange a message each way.

## Separating the client and relay

The Pi was already running the relay as a background service. What seemed odd was that I was installing the same command I'd use to open a chat.

At first I left the client in `src/main.rs` and put the relay in `src/bin/vayud.rs`. I wanted to be able to find either program by its command, so I moved the client alongside the relay and called it `vayu.rs`.

- [`vayu.rs`](/Vayu/src/bin/vayu.rs) opens the client. I kept this as the default so I can still type `cargo run` to start a chat.
- [`vayud.rs`](/Vayu/src/bin/vayud.rs) starts the relay. It can run under systemd on the Pi without anyone there to unlock a profile.

Only `vayu` loads the [terminal interface](/Vayu/src/cli/mod.rs). Both programs still use the same [relay code](/Vayu/src/relay.rs), so I didn't have to change how they send or queue messages.

I ran the [terminal tests](/Vayu/tests/cli.rs) with the two executables. Bell and Watson could still exchange messages and reopen their chat. I also tried giving `vayud` a profile directory. It rejected the option without printing the directory name.

### Updating the Pi

I wanted to update the relay from my development machine without taking it offline for the whole build. My [update script](/tools/relay/update.sh) sends the committed source over SSH and builds `vayud` on the Pi while the old relay is still running. I still have to choose a good time to restart it, as someone who is offline could have messages waiting.

I checked which process was listening on `127.0.0.1:7000` after the update. It had changed from `vayu` to `vayud`. Tor kept running and I received two different login challenges through the same onion address.
