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

When I switched the Pi from `vayu relay` to `vayud`, Tor kept running. I received two different login challenges through the same onion address.

I tried automating updates with shell scripts. With one Pi to look after, I found it simpler to [build from a Git checkout on the Pi](/tools/relay/README.md#building-on-the-pi). I can leave the relay running while I build and choose when to restart it. That matters because a restart clears any messages and receipts still waiting in memory.

I compared the build from the checkout with the executable already running on the Pi. They were identical, so I left the relay running.

If I distribute Vayu later, I'd consider adding `vayu update` and `vayud update`. I'd want both to check a release signature before installing anything. I'd also keep update checks optional so opening a chat doesn't contact a download server.

## Phase 2: sending messages through Tor

My first test stopped at the relay's login challenge. This time I wanted Watson to see a message from Bell and be able to reply.

I added `--tor` to the client. The [new connection code](/Vayu/src/relay/onion.rs) checks the address and asks Tor to connect. Once I have that socket, I can use the [same mailbox login](/Vayu/src/relay/login.rs) as I do locally. I didn't need to change the relay on the Pi.

I ran [two copies of the Rust client](/Vayu/tests/terminal/onion.rs) with temporary profiles. Watson received “Tea is ready.” and Bell received “On my way.” Both senders got a signed receipt. The clients shared one machine and one Tor service, so this only checked the exchange on one network.

At the moment I have to paste the address every time I use `--tor`. Next I'll save it with the profile.

## Phase 3: remembering the relay

I could reopen a chat without asking Watson for another invitation, but I still had to find the Pi's address every time. I added the [relay choice](/Vayu/src/profile/route.rs) to the encrypted profile. I only save the address once the relay has accepted the mailbox login. If I paste the wrong address and Tor can't reach it, I can try again.

I closed both clients after the exchange and started each with just `vayu`. I entered their passphrases and both terminals resumed the chat. Bell sent “Back again.” and got a signed receipt for message #2.

I also tried opening a Tor profile against a local relay. Vayu refused the connection. I use a separate profile with `--port` for local tests. Next I'll check what happens if Tor stops while I'm using the messenger.

## Phase 4: what happens if Tor stops?

When I first tried to connect, the error left me wondering whether to check Tor on my machine or the relay on the Pi. Vayu now tells me if it can't reach the local proxy. I added `--socks-port` so I could [stop a second copy of Tor](/Vayu/tests/terminal/outage.rs) without interrupting the one I normally use.

I paused Tor just before Bell sent “Waiting for Tor”. Bell saw `Relay acceptance is unconfirmed.` Both clients lost their connection and I couldn't reopen Bell's chat while Tor was down.

Once Tor was back I reopened both profiles. Vayu retried the message for me, Watson received it and Bell got a signed receipt. When I typed `/retry` there was nothing left to send.

I [checked the connections](/docs/project/testing/README.md#o12-stopping-tor) as well. Each copy of Vayu only tried the port I'd given it. Next I'll put Bell and Watson on separate networks and check what the Pi can see.

## Phase 5: collecting a message later

I wanted to be sure the Pi could hold a message while both clients were closed. I added a [delayed exchange](/Vayu/tests/terminal/onion.rs) which closes Watson's copy of Vayu before Bell sends “See you tomorrow.” I waited for the relay to say it had queued the message, then closed Bell's copy too.

Watson collected the message when he came back. I closed his copy before reopening Bell's, so the Pi had to hold the signed receipt as well. Bell received it and `/retry` found nothing left to send.

I also wrote a [small check for the Pi](/Vayu/tests/relay_observation.py). My first test used one machine for both clients. I then put Bell on my laptop using my phone's hotspot and ran Watson on the Mac at home. Each had its own copy of Tor.

The same exchange worked on [two separate networks](/docs/project/testing/README.md#o11-what-the-relay-sees). The Pi saw four connections to Vayu, all from its own copy of Tor on `127.0.0.1`. I found neither client's IP address in the relay's journal.
