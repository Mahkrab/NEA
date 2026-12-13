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

With Tor listening locally on port 9050, I can repeat the check from the project root. I only need the public hostname from the Pi.

```zsh
ssh pi 'cat ~/.local/share/vayu-relay/onion/hostname' | uv run Vayu/tests/onion.py
```

I stopped at the challenge, before either client had to prove ownership of a mailbox. Next I'll connect the Rust clients and exchange a message each way.
