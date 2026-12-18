# Testing

## Milestone 1: local messaging

I tested the [objectives](/docs/project/analysis/README.md#objectives-and-success-criteria) that I could check with two clients and a relay on the same machine. I used temporary profiles on Ubuntu 24.04 under WSL2 with Rust 1.98.1 on 12 December 2026.

| Objective | What I tried | What happened |
| --- | --- | --- |
| **O01** Identity without registration | Create two profiles and start a chat. | Each profile had a different identifier and signing key. I only needed a passphrase to create one. Bell and Watson were local contact names. |
| **O02** End-to-end encryption | Send known text in both directions and inspect the forwarded bytes. | Neither message appeared as plain text in its payload. Watson recovered “Hello, Watson. Can you hear me?” and Bell received “Loud and clear, Bell.” |
| **O03** Reject altered messages | Change one bit of an encrypted message, then send the original. | Watson's terminal reported a rejected payload and displayed no message. The original then appeared correctly. In a separate test, a client couldn't decrypt a message from another conversation. |
| **O04** Verify a contact | Enter the wrong fingerprint, then the correct one. | The first attempt left the contact unverified and blocked `/chat`. The correct fingerprint let me start the conversation. Vayu remembered the key after a restart. |
| **O05** Block sending after a key change | Give Bell a different key for Watson during a chat. | The first run exposed a fault. After the fix, cancelling or entering the wrong fingerprint blocked sending. Verifying the replacement let me start a new chat and send again. |
| **O13** Protect saved profiles | Try a wrong passphrase, then reopen the saved profile with the correct one. | The failed attempt left the database unchanged. I recovered the same identity and continued the chat after refreshing the routes. |

I checked the [relay code](/Vayu/src/relay/server.rs) as well as the message bytes. It keeps a list of routes and connections and forwards the payload unchanged. It can see the route, frame type and size. I found no client decryption keys in its state or in the [frame layout](/Vayu/src/relay/frame.rs).

For O05 I also ran the release executable from a temporary installation. A script drove the terminal prompts and supplied the fingerprints directly from the test clients. After cancelling verification, I checked the original fingerprint again and could carry on without another `/chat`.

The [development notes](/docs/project/development/milestones/01/README.md#phase-5-testing-the-local-messenger) show how I reproduced and fixed the fault.

### Repeating the tests

I ran both builds from the repository root.

```zsh
cargo test --locked --manifest-path Vayu/Cargo.toml
cargo test --locked --manifest-path Vayu/Cargo.toml --no-default-features
```

All 27 tests passed in the normal build. All 13 applicable tests passed without SQLCipher, including the checks that Vayu refused to create or open an unprotected profile.

The [terminal](/Vayu/tests/cli.rs), [relay](/Vayu/tests/relay.rs), [client](/Vayu/tests/unit/client.rs) and [profile](/Vayu/tests/profile.rs) tests cover the checks above. Both users were online. The relay accepted the altered message for forwarding even though Watson rejected it. I'll check that a rejected message produces no receipt once recipient acknowledgements exist.

## Milestone 2: authenticated mailboxes

I used temporary profiles and a relay on the same machine. I kept Bell connected while Watson left and came back. I assumed the third user knew Watson's public address and had seen a successful login, but didn't have his private key.

| What I tried | What I expected | What I observed |
| --- | --- | --- |
| [Claim Watson's address](/Vayu/tests/unit/relay.rs) with another profile | Refuse the claim whether Watson is online or offline. | Both connections were rejected and closed. The third profile could still log in to its own mailbox. |
| [Reuse an accepted proof](/Vayu/tests/relay/login.rs) | Require a fresh answer on each connection. | Both the original relay and a new relay rejected the old proof. Each accepted a fresh one. |
| [Reconnect Watson](/Vayu/tests/unit/relay.rs) | Keep the same chat and deliver only to the intended mailbox. | Bell saw an unavailable recipient while Watson was offline. After reconnecting, Watson decrypted “Back online?” and Bell decrypted “Yes, Bell.” The third connection received no message bytes. |
| [Restart both clients and the relay](/Vayu/tests/terminal/resume.rs) | Resume the verified conversation without another invitation. | Both clients could send again. After I confirmed `/reset`, reopening that profile left no chat selected. |
| [Reopen a chat after a key change](/Vayu/tests/cli.rs) | Keep sending blocked until I verify the key. | The warning survived the restart. Cancelling verification left the block in place. |

These checks cover encrypted messages, key changes and reopening a saved chat for [O02, O05 and O13](/docs/project/analysis/README.md#objectives-and-success-criteria). They give me evidence for the login part of O10. I can't sign off O10 until I've tested collection and acknowledgement of queued messages.

I ran the [same two builds](/docs/project/testing/README.md#repeating-the-tests) on Ubuntu 24.04 under WSL2 with Rust 1.98.1. When the builds overlapped, the terminal test without SQLCipher unexpectedly connected. Both builds put the executable at `Vayu/target/debug/vayu`. I ran them one at a time and checked that the build without SQLCipher refused to create a profile.

All 47 tests passed in the normal build and all 16 passed without SQLCipher. I can repeat the three-profile check from the project root with this command.

```zsh
cargo test --locked --manifest-path Vayu/Cargo.toml --lib \
  mailbox_owner_reconnects_after_rejected_claims
```

## Milestone 3: delayed delivery

I used two temporary profiles on Ubuntu 24.04 under WSL2 with Rust 1.98.1 on 13 December 2026. I kept the local relay running while Bell and Watson took turns going offline. For [O10](/docs/project/analysis/README.md#objectives-and-success-criteria) I also used a third profile with its own mailbox key.

| Objective | What I tried | What I observed |
| --- | --- | --- |
| **O06** Delayed delivery | [Send a message](/Vayu/tests/terminal/resume.rs) with Watson offline. Wait for the relay to accept it, then close Bell's client. | Watson saw “A delayed exchange” when he reopened his profile. Bell was still offline. |
| **O07** Removal | [Advance the queue clock](/Vayu/tests/unit/queue.rs) to just before 14 days, then to the deadline. Separately, confirm just the first of two waiting messages. | Watson decrypted both messages in order with one nanosecond left. At 14 days the queue held zero bytes and even the earlier selection was unavailable. In the [receipt test](/Vayu/tests/relay/receipts.rs) only the second message remained. |
| **O08** Delivery status | [Interrupt the send](/Vayu/tests/terminal/interrupted.rs) before the relay sees it, then lose the relay's reply on the next attempt. | Bell saw `Relay acceptance is unconfirmed.` followed on reopening by `Retry interrupted.` Neither attempt showed acceptance. A successful retry showed `Awaiting receipt.` before Watson reconnected and confirmed it. |
| **O09** Repeated delivery | Stop Watson's receipt after his terminal displays the text. Reopen both clients. | Watson saw “Did you get this?” once across both sessions. Bell got confirmation for message #1. In a [separate test](/Vayu/tests/terminal/resume.rs), deliberately typing the same words again produced a new message and a second receipt. |
| **O10** Mailbox ownership | [Claim Watson's mailbox](/Vayu/tests/unit/relay.rs) with a different key and replay a previous login. [Sign a receipt](/Vayu/tests/relay/receipts.rs) from a different mailbox, alter the identifier and reuse an old signature. | The third profile received no messages. Watson could still collect his. Only his valid receipt removed the intended copy. Sending it twice produced just one confirmation for Bell. |

I also checked what happened when Watson couldn't decrypt a message. I changed one byte of the first of 64 encrypted messages. Watson saw the other 63 in order. When I connected again, only the damaged message was waiting.

I used a controlled clock for the 14-day check. The terminal tests ran over a few seconds. Restarting the relay still clears its queue, so delivery after a restart depends on Bell reconnecting with a pending copy. A receipt tells me Watson's client processed the message. I can't tell whether he read it.

I ran the [two test builds](/docs/project/testing/README.md#repeating-the-tests) separately. All 66 tests passed in the normal build and all 23 passed without SQLCipher. I can repeat the [interrupted exchange](/docs/project/development/milestones/03/README.md#phase-5-testing-an-interrupted-conversation) from the project root.

```zsh
cargo test --locked --manifest-path Vayu/Cargo.toml --test cli interrupted_exchange
```

## Milestone 4: connecting through Tor

I used a [stand-in for Tor](/Vayu/tests/onion.rs) to inspect the request. It received the full onion hostname and port 7000. I tried a refused connection, an unsupported login method and a truncated reply. In each case Vayu stopped before sending a mailbox proof. I also sent a valid reply and the relay challenge together to check that Vayu read exactly the right number of bytes.

For the [live test](/Vayu/tests/terminal/onion.rs) I checked the Pi's hostname against my backup over SSH. I passed the address straight to the test without storing it in the repository. With Tor listening on `127.0.0.1:9050`, I can repeat the exchange from the project root.

```zsh
ssh pi 'cat ~/.local/share/vayu-relay/onion/hostname' |
  cargo test --locked --manifest-path Vayu/Cargo.toml --test cli live_onion_exchange -- --ignored
```

Both clients logged in, verified each other's invitations and exchanged messages. Each sender saw `Message #1: recipient confirmed receipt.` I run this test separately because it uses a real relay. Both clients used the same network, so I checked [O11](/docs/project/analysis/README.md#objectives-and-success-criteria) on separate networks later.

### Reopening a remote profile

I gave each client a temporary default data directory on Linux. This let me start both with just `vayu` without touching my own profile. On the first run Watson timed out waiting for Bell's first message, before I reached the restart. I added a check for the relay's reply to each send so I could see which step failed. The next two runs passed, including the exchange after reopening. I couldn't establish what caused the first timeout.

In the [profile tests](/Vayu/tests/unit/route.rs) I upgraded an older chat and compared the pending ciphertext before and after. The bytes matched. I also tried an empty address, an invalid hostname and a missing database column. All three stopped the profile opening. A [rejected mailbox login](/Vayu/tests/onion.rs) left the relay choice unset.

### O12: stopping Tor

I wanted to know where Vayu tried to connect when Tor stopped. For the [outage test](/Vayu/tests/terminal/outage.rs) I used `strace` on Linux to record the sockets each client opened and where it tried to connect. I left my usual Tor service running on port 9050 so I'd also spot a switch back to the default port.

I ran this from the project root with `tor` and `strace` on my path.

```zsh
ssh pi 'cat ~/.local/share/vayu-relay/onion/hostname' |
  cargo test --locked --manifest-path Vayu/Cargo.toml --test cli live_tor_outage -- --ignored
```

My first run stopped when I tried to reopen the profiles. I'd built Vayu without SQLCipher during the test, replacing the executable it was using. On the next run Watson waited 90 seconds for Tor to reopen the connection and timed out. I couldn't tell why, so I kept the same time limit and repeated the test.

The repeat passed. I checked six client launches, covering the first login with Tor stopped, both sides of the interrupted chat, Bell reopening while offline and both clients reconnecting. Each opened one TCP socket and tried only the chosen port on `127.0.0.1`. I saw no direct relay connection or local DNS request from Vayu. This check covers the client processes on this machine. Tor makes its own connections separately.

Bell's message stayed unconfirmed until I restarted Tor and reopened the profiles. Watson received “Waiting for Tor” and Bell got a signed receipt for message #1. I tried `/retry` again and saw `No messages awaiting confirmation.`

### O11: what the relay sees

I ran the [delayed exchange](/Vayu/tests/terminal/onion.rs) twice against the Pi. Both times Bell saw `Relay queued the message in memory.` I closed Bell's client before Watson collected “See you tomorrow.” Watson was offline again by the time Bell got the signed receipt for message #1.

On the second run I used a [Python script](/Vayu/tests/relay_observation.py) to sample established connections to port 7000 on the Pi for 35 seconds. I saw four different source ports, with at most two connections open at once. All four used `127.0.0.1`, the address Tor uses to reach Vayu on the Pi. The relay service wrote no journal entries during that time.

I checked the [frame layout](/Vayu/src/relay/frame.rs) too. The client answers the login challenge with a mailbox public key and signature. A message carries the destination mailbox and encrypted MLS data. A [receipt](/Vayu/src/relay/receipt.rs) carries a message identifier and signature. None of these fields asks for the client's IP address. The relay can still link activity to a mailbox and see message sizes and timing.

#### Repeating the check

I start the observation in one terminal. The number is how many seconds to watch. I allow longer for a manual run.

```zsh
ssh pi 'python3 - 35' < Vayu/tests/relay_observation.py
```

Once the Pi is watching, I run this in another terminal for the automated check on one machine.

```zsh
ssh pi 'cat ~/.local/share/vayu-relay/onion/hostname' |
  cargo test --locked --manifest-path Vayu/Cargo.toml --test cli live_delayed_exchange -- --ignored
```

#### Checking O11 on separate networks

I connected my laptop to my phone's hotspot and left the Mac on my home network. I built Vayu from the same source and lockfile on both machines. I used SSH to control Watson's terminal on the Mac. Each client connected to the Pi through its own Tor service.

1. I verified the fingerprints, started a chat and closed Watson's client.
2. Bell sent “See you tomorrow.” I waited for the queue reply and closed Bell's client too.
3. I reopened Watson's profile on the Mac. It displayed the message while Bell was offline. I closed Watson again.
4. I reopened Bell's profile on the laptop. Vayu confirmed receipt of message #1 and `/retry` found nothing outstanding.

I kept the Pi's observation running from before the first login until both clients had closed. My first complete run included two extra connections from a separate login challenge check. I repeated the exchange with fresh profiles and no other checks running.

This time I counted four source ports, one for each login, with at most two connections open together. Every peer address was `127.0.0.1`. The relay service wrote no journal entries during the exchange.

This meets O11 for the workflow I tested. The Vayu relay could see the local Tor connection and the mailbox details described above. I didn't test whether an observer elsewhere could link the two clients by comparing traffic timings.

## Milestone 5: using the terminal

### O14 — switching chats and checking delivery

I ran the [terminal tests](/Vayu/tests/terminal/screen.rs) with temporary profiles and a local relay. The tests send key presses and clicks to the client and check what appears on screen.

| What I tried | What I saw |
| --- | --- |
| Type a draft before starting the chat | On the first run Ctrl+G asked me to clear the draft and Watson never joined. After the fix I could start the chat and the text stayed in the editor until I pressed Enter. |
| Verify Watson and Holmes, then switch halfway through “Blue notebook” | Watson's draft stayed in his chat. I typed “Green folder” for Holmes. |
| Receive Watson's reply while typing to Holmes and resize from 80 × 24 to 110 × 28 | I still saw “To Holmes” above “Green folder”. Holmes received that message. |
| Send “Blue notebook” while Watson was offline and reopen Bell | Bell saw “Queued”. When Watson came back he received “Blue notebook” and Bell saw “Confirmed”. |

I can repeat these checks from the project root with `cargo test --locked --manifest-path Vayu/Cargo.toml --test cli terminal::screen`.
