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
