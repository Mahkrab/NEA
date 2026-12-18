# Documented design

This describes how I intend Vayu to meet the [analysis objectives](/docs/project/analysis/README.md#objectives-and-success-criteria). The [project plan](/docs/project/plan/README.md) sets out the order of work. I have labelled features that are still proposed.

## Architecture and identity

The **client** manages keys, encrypts messages and reads them. The **relay** routes encrypted envelopes. The local workflow uses two command-line clients and a loopback relay.
```mermaid
flowchart LR
    subgraph sender["Sender's device"]
        compose["Write a message"] --> encrypt["Encrypt and authenticate"]
        senderKeys["Private keys stay here"] --> encrypt
    end
    subgraph server["Relay: not trusted with message contents"]
        route["Route encrypted envelopes"]
        queue["Encrypted messages in memory"]
        route --> queue
    end
    subgraph recipient["Recipient's device"]
        decrypt["Verify and decrypt"] --> read["Read the message"]
        recipientKeys["Private keys stay here"] --> decrypt
    end
    encrypt -->|"Encrypted envelope"| route
    queue -->|"Online delivery"| decrypt
    queue -->|"Collect on reconnect"| decrypt
```

The relay sees both mailbox addresses and the encrypted bytes. It works out the [message identifier](/docs/project/design/README.md#confirming-receipt) from those bytes and keeps track of expiry itself. Private keys and readable messages stay on the clients.

Clients create their keys locally. I save each verified contact's [mailbox address](/docs/project/design/README.md#mailbox-addresses) alongside their local name. The relay uses that address to find the contact’s current connection.

I compare contact key fingerprints through a trusted channel outside the relay. The client warns if an invitation uses a different key for a contact I have already verified.

[TODO] I need to finish thie

my initial design is to reach the relay through a Tor onion service and prevent direct fallback when Tor is unavailable. This is intended to meet [objectives O11 and O12](/docs/project/analysis/README.md#objectives-and-success-criteria). I will check that the relay cannot see either client's originating IP and that the client makes no direct connection to the relay. The relay will still see the routing identifiers and the timing and size of the traffic it handles. I will minimise retained metadata and avoid logging secrets or contact details. [Tor onion services](https://support.torproject.org/tor-browser/features/onion-services/) · [Limits of onion routing](https://support.torproject.org/about-tor/security/attacks-on-onion-routing/)

## Encryption

Messages will be encrypted and decrypted by clients. Remote connections will use an authenticated encrypted transport. I will verify the configured onion, mmmm onions, service address. Any additional TLS layer will verify its certificate. I will use established libraries, secure randomness and authenticated encryption, rejecting invalid messages without falling back to readable text.

My initial choice is **Messaging Layer Security (MLS)** through [OpenMLS](https://docs.rs/openmls/0.9.0/openmls/) for twoclient conversations. MLS is a documented messaging standard that supports starting a conversation when a recipient is offline. OpenMLS provides a Rust implementation, so I can use an established protocol while focusing on Vayu’s client and relay.

Identities will use signing keys and credentials containing opaque identifiers. Contacts will pin verified keys. Public [key packages](https://book.openmls.tech/user_manual/create_key_package.html) allow offline conversation setup; their private parts (ha funny) stay on the recipient's device.

MLS key-state changes need consistent ordering. Delayed messages need bounded retention of old keys, trading some [forward secrecy](https://book.openmls.tech/forward_secrecy.html) for delayed delivery. I will define limits alongside expiry. Relay access control and receipts remain Vayu's responsibility; I will not claim cryptographic deniability.


## Mailbox addresses

Watson gets a new connection each time he starts Vayu. I wanted Bell to be able to reach him using the address he'd already saved, even if the relay had also restarted.

I chose a separate Ed25519 key pair for each mailbox. **The 32-byte public key is the address.** The existing MLS identifier is a random label, so knowing it wouldn't prove who controls the mailbox. With a separate key I can prove ownership to the relay without using the MLS signing key for logins. The trade-off is that the relay can link visits to the same mailbox.

### How I save a contact's address

I put the address inside the [signed MLS key package](https://www.rfc-editor.org/rfc/rfc9420.html#section-10) using a [private-use extension](https://www.rfc-editor.org/rfc/rfc9420.html#section-17.3) numbered `0xF001`. Bell checks Watson's fingerprint as before. Once verified, the client saves the signing key and the address together. Reconnecting doesn't change the address. If the same signing key advertises a different mailbox, Vayu rejects the invitation and keeps the saved address.

If Watson's signing key changes, Bell has to verify it again. Until then, Vayu blocks access to the saved contact's address. Verifying a replacement identity replaces the old address and ends the old conversation.

### Proving ownership to the relay

Anyone with Watson's invitation can see his mailbox address. I need the relay to check that the client connecting as Watson also has the private key. I use the same check the first time he connects and every time he comes back.

```mermaid
sequenceDiagram
    participant W as Watson's client
    participant R as Local relay
    W->>R: Open a connection
    R->>W: Send a fresh 32-byte challenge
    W->>W: Sign the login label, address and challenge
    W->>R: Return the address and signature
    R->>R: Check the proof and whether the mailbox is free
    alt Valid proof and mailbox free
        R->>W: Confirm mailbox registration
        R->>W: Send any waiting messages in order
    else Invalid proof or mailbox already connected
        R-->>W: Refuse the new connection
    end
```

I give the client five seconds to answer. The client does this automatically once I've unlocked the profile. The fixed label ties the signature to a Vayu mailbox login. The relay uses the address as the [Ed25519 verification key](https://docs.rs/ed25519-dalek/2.2.0/ed25519_dalek/struct.VerifyingKey.html#method.verify_strict) and checks the signature against the challenge it sent on that socket. It accepts one attempt. A new connection gets a different challenge, so a recorded answer won't work again.

I keep the challenges and live connections in memory. I allow one connection per mailbox so opening a second copy of a profile can't interrupt the first session. Disconnecting frees the mailbox. Restarting the relay clears the whole list.

This check assumes I started the intended local relay. It proves control of a mailbox to that relay. The client still has no way to verify the relay's identity. I use the authenticated address both to select waiting messages and to check who can confirm them for [O10](/docs/project/analysis/README.md#objectives-and-success-criteria).

## Client storage

Each client uses a default profile directory unless I choose another with `--profile`. Keys, contacts and conversation state go in **SQLite encrypted with [SQLCipher](https://www.zetetic.net/sqlcipher/design/)**, unlocked through a hidden passphrase prompt. SQLite gives me a structured store, and SQLCipher protects its data at rest. This lets the client reopen its identity and conversation without requiring the user to manage individual key files. The client requires SQLCipher and asks for the passphrase through the terminal.

The protected profile uses OpenMLS's SQLite provider with SQLCipher. I keep the relay choice in the same encrypted database. Each profile remembers its own choice. Bell and Watson still need to use the same relay to reach each other. The relay keeps its queue in memory. Restarting it clears the queue and any signed receipts it has kept for senders.

The encrypted database holds the mailbox key pair. Vayu upgrades older profiles (versions 1–4) to version 5 in one transaction. This keeps any [unconfirmed messages and received identifiers](/docs/project/design/README.md#retrying-a-message). I keep the saved relay choice from version 4. For earlier versions I leave that choice unset until I log in. The existing identity, contacts and conversation stay in place. Older clients can't open the upgraded database. If a saved mailbox key is missing or damaged, Vayu stops instead of quietly giving me a different address.

Old keys must be removed when no longer needed. Encryption does not prevent restoring an old database, so restored profiles will need fresh conversations. Secure deletion remains a limitation. Portable storage and memory-only operation remain optional and will need checks for logs, temporary files, swap and crash dumps.

## Application components

For local tests I run both clients and the relay on the same machine. Each client opens its own protected profile and connects to the relay over IPv4 loopback.

### Reaching the relay from another network

I use a Raspberry Pi for the permanent relay. I can keep Vayu listening on `127.0.0.1:7000` because [Tor on the Pi](https://community.torproject.org/onion-services/setup/) forwards connections from the onion service to that local socket. I don't need to open port 7000 on the router.

I run [Tor](/tools/relay/vayu-onion.service) and [Vayu](/tools/relay/vayu-relay.service) separately. Tor keeps the private key for the onion address on the Pi. I can restart Tor without losing Vayu's queue. Restarting Vayu itself still clears it.

I set up a remote profile with `vayu --tor`. I get the full onion address from the relay operator through a channel I trust. For my Pi I use SSH. I paste it at a hidden prompt so it stays out of my shell history. The [v3 address checksum](https://spec.torproject.org/rend-spec/encoding-onion-addresses.html) helps catch typing mistakes. Someone else's relay could have a perfectly valid address too, which is why I check where it came from.

I trust the Tor service on my machine to reach that address. By default Vayu opens a socket to `127.0.0.1:9050` and gives Tor the hostname and port 7000 in a [SOCKS5 request](https://spec.torproject.org/socks-extensions.html). This keeps the name out of the local DNS resolver. If Tor refuses the request, Vayu stops. Only after Tor connects does Vayu answer the relay's mailbox challenge.

If I run Tor on a different port I can use `--socks-port` for that session. Vayu still connects to `127.0.0.1`. I keep this separate from `--port`, which connects straight to a local test relay.

After the first successful login I save the checked address. Next time I run `vayu`, unlock my profile and let Vayu check the saved address again before connecting. If I've chosen a different directory I still pass `--profile`. A missing or damaged address stops the connection. I use a separate profile for local tests so a pending message can't accidentally be retried through a test relay.

### Responsibilities

| Part | Responsibility |
| --- | --- |
| Command-line client | Create or open a profile, add and verify a contact, connect, send text and display received messages or errors. |
| Profile store | Protect each client's identity keys, contact records and MLS conversation state. |
| Messaging | Use OpenMLS to create and process key packages, group setup messages and encrypted application messages. |
| Relay | Check mailbox ownership, forward live messages and return queued messages when the owner reconnects. It has no client private keys. |

One session owns the unlocked profile and its OpenMLS state. It handles my commands and incoming messages in order. A separate reader listens to the relay. I can carry on typing while messages arrive because only the interface draws on the screen.

### Example command-line session

I use `vayu` for the client and `vayud` for the relay. The relay has no profile to unlock and can run under systemd without a terminal. Both use the same Rust library for the messages they exchange.

I can install both from the repository root.

```zsh
cargo install --path Vayu --locked
```

For a local test I start the relay and both clients in separate terminals. I give Bell and Watson their own test directories and specify the port each time.

```zsh
# Relay terminal
vayud

# Bell's terminal
vayu --profile ~/vayu-bell-local --port 7000

# Watson's terminal
vayu --profile ~/vayu-watson-local --port 7000
```

The local relay listens on port 7000 by default. If I choose a different port with `--port`, I pass it to all three commands. On first launch the client offers to create the profile and asks for the passphrase twice with echo disabled. It asks once when reopening an existing profile.

I can use `vayu --plain` for the original line interface. Both clients run `/share` and exchange their invitation lines. Bell enters `/add Watson` and pastes Watson's invitation. Watson enters `/add Bell` and pastes Bell's invitation. The prompt accepts either the `vayu2:…` token or its full `Invitation:` line. I keep the fingerprint on a separate line. For a new or changed key, I enter the complete fingerprint obtained through a trusted channel when the client prompts for it. The client saves the key only if that fingerprint matches.

Once both clients have added the other contact, Bell runs `/chat`. Watson waits for the client to report that the conversation is ready. Then both can type a message and press Enter. `/help` lists the commands, `/send TEXT` handles messages starting with a slash, and `/quit` closes the client.

### Terminal interface

With the original `>` prompt I had to look back through the terminal to see who I'd selected. When I saw three retries followed by three rejected messages, I couldn't tell which were outgoing and which were incoming.

For [O14](/docs/project/analysis/README.md#objectives-and-success-criteria) I kept the usual `vayu` command and passphrase prompt. Once I've logged in, I use [Ratatui](https://ratatui.rs/) to draw the screen and Crossterm to read keys, clicks, pasted text and changes to the terminal size.

I took the idea of keeping shortcuts next to the actions from looking at [terminal apps](https://ratatui.rs/showcase/apps/). I also liked being able to bring up a list of commands from the keyboard, as in [GitHub's command palette](https://docs.github.com/en/get-started/accessibility/github-command-palette). I can press `Ctrl+K` or click Actions. On a wider screen I can use the shortcuts in the sidebar directly.

```text
 VAYU                                              Tor connected

 MESSAGES              Watson                            Actions
   Watson
 Contacts      Ctrl+L  You  Confirmed
 QUICK ACTIONS         Are you free tomorrow?
 Share invite  Ctrl+S
 Add contact   Ctrl+N  Watson
 Start chat    Ctrl+G  What time?
 Retry pending Ctrl+R
                       To Watson
                       Around midday.                       Send

 Ctrl+K Actions   Ctrl+P Help   Ctrl+Q Quit
```

Once I've verified a new contact I can write a draft straight away. The button beside it says Start until the chat is ready. Starting a chat leaves the draft in place. I can check the recipient before I press Send.

I keep the draft separate from the messages above it. A signed receipt changes the status beside the matching message. A rejected incoming message gets a warning of its own. I keep up to 160 entries per chat in memory for this session. When I close Vayu, the protected profile still holds the encrypted messages waiting for confirmation.

I keep the [contact list](/Vayu/src/cli/session/ui/view/contacts.rs) separate from the open chat. I can click Contacts or press `Ctrl+L` to see the names saved in my profile. I can click a saved chat in the sidebar. In Contacts I can type part of a name, then use the arrow keys and Enter. I keep each result linked to its original contact so a click still opens the right chat after filtering. In the line interface I use `/open Watson`. If I've verified someone but haven't started a chat, I can use their invitation until I close Vayu. After that I need a fresh one.

I use a separate input box for the name, invitation and fingerprint so I can press Esc without losing my message. If the key has changed, I keep the warning even if I cancel. I need to check the new fingerprint through a trusted channel before I can send anything to that contact again.

I give each [conversation](/Vayu/src/profile/conversations.rs) its own MLS group. The open chat tells me where to send my next message. When a message arrives, I use its group identifier to find the right conversation. I check the contact's key and let OpenMLS authenticate the message before I put it in that chat or send a receipt.

If I switch to Holmes halfway through writing to Watson, the [draft and cursor](/Vayu/src/cli/session/ui/editor.rs) stay with Watson. I keep them in memory alongside the messages, scroll position and unread count for that chat. Closing Vayu clears them. I also clear them if I reset the chat or replace the contact's key.

If I'm reading older messages, a new reply might take up several lines. I count those lines when I next draw the chat so I can keep my place. I clear the unread count when I reach the latest message. That count stays on my device. The sender's receipt only tells them that my client accepted their message.

### Reopening a conversation

When I reopen Watson's profile, Vayu proves ownership of his mailbox to the relay again. It then reopens the last chat he selected. If Bell's key is still verified and his mailbox address is available, I see `Resumed conversation with Bell.` and can type my reply straight away.

I only need the single-use key package to start a conversation. Once both clients have joined, their profiles hold the MLS state they need to continue. If Bell sent a message while Watson was offline, it appears in the terminal automatically. Bell can already have closed Vayu by then.

If the contact's key has changed, Vayu pauses sending until I check the fingerprint again. If an older contact only has a signing key saved, I can use `/add` with a fresh invitation to fill in the missing address. Running `/reset` removes only the selected local conversation, its pending messages and its record of received identifiers. I keep the verified contacts.

### Contact invitation and local message envelope

The `vayu2:` invitation contains a public identifier, a public signing key and an MLS key package encoded together using URL-safe Base64. The client checks that the identifier and signing key match the signed package. It calculates a SHA-256 fingerprint from the signing key for me to compare.

I take the mailbox address from the signed package. If I paste an older `vayu1:` invitation, Vayu ignores its temporary route and applies the same checks. An invitation without a signed mailbox address is rejected.

Each `/share` produces a fresh single-use package with the same mailbox address. The private package material stays in the protected profile. An invalid invitation or a failed fingerprint comparison leaves the saved contact key unchanged. [OpenMLS key packages](https://book.openmls.tech/user_manual/create_key_package.html)

I use version 6 of the local relay protocol so the relay can pass signed receipts back to the sender. The clients and relay check the version during login. The invitation format stays the same.

| Field | Size | Purpose |
| --- | --- | --- |
| Length | 4 bytes | Number of bytes that follow, in big-endian order |
| Version and type | 1 byte each | Identify the protocol and how to read the frame |
| Destination | 32 bytes | Only present on a Welcome or an encrypted message |
| Payload | Depends on the type | Login data, an MLS payload up to 64 KiB, a 96-byte receipt, a 160-byte confirmation or an empty status response |

The relay checks the length and header before allocating space for the payload. The address is visible to the relay and sits outside the data authenticated by MLS.

### Setting up a conversation

The sender creates an MLS group, adds the recipient using the verified key package and sends the resulting Welcome through the relay. The recipient uses their private key-package material to join and checks the sender against the contacts awaiting setup. I reject a Welcome if I can’t match it to exactly one verified contact. Each client decides which contact to trust.

```mermaid
sequenceDiagram
    participant A as Sender client
    participant R as Local relay
    participant B as Recipient client
    B->>A: Share public MLS key package through the trusted channel
    A->>A: Validate package and match the verified contact key
    A->>A: Create group and add recipient
    A->>R: Send Welcome to recipient mailbox
    R->>B: Forward Welcome
    B->>B: Join group and verify the expected contact
    A->>A: Encrypt message with OpenMLS
    A->>R: Send encrypted message to the same mailbox
    R->>B: Forward encrypted message
    B->>B: Authenticate and decrypt before display
```

The relay can see which mailboxes are communicating, when they send data and how much they send. The clients encrypt the message contents before submission.

### Sending and receiving

Each time Bell sends a message, Vayu checks that Watson is still verified, reads his saved mailbox address and checks that he's the contact in the active conversation. It asks OpenMLS to encrypt the text and saves the resulting bytes in Bell's profile before sending them.

I still need both clients online for `/chat` so Watson can join straight away. Once they have a chat, the relay [queues each message](/docs/project/design/README.md#offline-delivery) before trying to forward it. Even when Watson is online, he could lose his connection just as the relay writes to his socket.

The receiving client checks the destination matches its own mailbox and the message belongs to the expected conversation, lets OpenMLS authenticate and decrypt it, and only displays text after successful processing. A reply follows the same path in the other direction. The relay tells Bell whether it wrote to Watson’s socket or put the message in the queue. Neither reply tells Bell that Watson’s client processed the message.

### Errors and stored state

| Situation | Intended response |
| --- | --- |
| Incorrect passphrase or inaccessible profile | Report that the profile could not be opened. Keep the existing profile intact. |
| Invalid or expired mailbox proof | Close the connection. Require a fresh challenge on the next attempt. |
| Mailbox already connected | Keep the original session open and tell the second client to close it before trying again. |
| Unverified contact, changed key or invalid key package | Explain the problem and block conversation setup or sending until verification succeeds. |
| Malformed frame, wrong conversation or modified ciphertext | Reject the input and show no message text. Do not report recipient acceptance. |
| Recipient offline | Queue the message if there is space. For a Welcome, report that the recipient is unavailable and roll back the new group so I can retry. |
| Queue full | Refuse the new message, keep the earlier ones and leave the sender connected. |
| Invalid receipt signature | Close that connection and leave the waiting messages in place. |
| Relay connection lost | Report an unconfirmed result. A lost response leaves me unsure whether the relay forwarded or queued the message. |
| Failure while storing changed MLS state | Stop the operation and report the error. Do not continue using state that may be inconsistent. |

The protected profile needs the identity signing key, verified contact keys, private key-package material and MLS group state. OpenMLS stores sensitive group state through its configured storage provider, so I must protect both its confidentiality and integrity. I will use SQLCipher for the persistent profile and verify that a wrong passphrase cannot open it. The implementation must preserve consistent state when storing an update or sending fails. I will check the provider's transaction behaviour before claiming crash-safe recovery. [OpenMLS storage requirements](https://book.openmls.tech/user_manual/persistence.html)

### Checks for the first implementation

- Start two clients with separate profiles and no personal registration details, then verify their public keys through the manual exchange.
- Send a known message in each direction through the relay and check that each intended recipient receives the correct text. Inspect the relay's message payloads and confirm that it has no client private keys.
- Change an encrypted message and attempt to process it as an unrelated client. Both attempts must be rejected without displaying the message.
- Replace a previously verified contact key and confirm sending is blocked until the user verifies the replacement.
- Reopen a profile using the correct passphrase and continue a conversation. Check that an incorrect passphrase fails and leaves the profile intact.
- Disconnect the recipient, send a message and wait for the relay to confirm it has queued it. Close the sender and check that the recipient sees the text on reconnecting. Check a lost relay connection separately.


## Offline delivery

If Watson closes Vayu after starting a chat, Bell can still send him a message. The relay keeps the encrypted bytes, their identifier, both mailbox addresses and the time it accepted the message. It needs Bell's address to return the receipt. The relay uses the frame type to decide what to queue. Only Watson's client can check whether the contents belong to their chat.

I chose **14 days** so Watson can be away for up to two weeks. I use the relay's own clock to measure elapsed time. As every message has the same lifetime, the oldest one expires first. The relay checks for expired messages before adding or collecting them and once a second while idle.

I allow **64 unconfirmed messages per mailbox**, including live messages. At 64 KiB per frame, one destination can take up to 4 MiB. Across the relay I allow **1,024 messages or 16 MiB of payloads**, whichever fills up first. That leaves room for other mailboxes and puts a limit on the number of small messages I have to check. These are starting limits for the local relay. Anyone with a valid login and Watson's address could still fill his allowance.

### Collecting messages on reconnect

Watson already has to prove which mailbox he owns when he logs in. I use that address to select his waiting messages, so there's no command where he can ask for somebody else's mail.

I want a message Bell sends just as Watson reconnects to arrive after the ones he sent earlier. The relay registers Watson and selects his messages together. It then sends the login confirmation followed by the waiting messages, oldest first. Only Watson's connection has to wait for those writes. I check the time again before sending each message in case it expired while the relay was busy sending the previous one.

Watson's client checks each new message with OpenMLS in the same way as a live message. If Watson disconnects halfway through, the relay still has the messages he hasn't confirmed.

### Confirming receipt

If Bell sends “Hello” twice, I want Watson to receive both messages. I use the SHA-256 hash of the **encrypted bytes** as the identifier. Encrypting the same text again gives different bytes. Sending the original bytes again gives the same identifier, so the relay can keep one waiting copy for that mailbox without restarting the 14 days.

Once Watson's client has checked the message and saved the updated conversation, it signs the identifier with his mailbox key. I include the mailbox address, the challenge from this login and a fixed label for receipts in what he signs. That way I can check which connection the receipt belongs to and keep it separate from a login proof.

The receipt contains the 32-byte identifier and a 64-byte Ed25519 signature. The relay takes the address from the login and checks the signature before removing the matching copy. A second receipt for the same message has nothing left to remove.

```mermaid
sequenceDiagram
    participant A as Sender
    participant R as Relay
    participant B as Recipient
    A->>A: Encrypt and save the message
    A->>R: Submit encrypted envelope
    R->>R: Hash the ciphertext and queue it for B
    R-->>A: Confirm queue acceptance
    Note over R,B: Keep until receipt or expiry
    B->>R: Reconnect and prove mailbox ownership
    R-->>B: Return queued envelope
    B->>B: Verify, decrypt and save the updated conversation
    B->>R: Sign and return the message identifier
    R->>R: Check the signature and remove the matching copy
    R-->>A: Return signed receipt, address and login challenge
    A->>A: Verify signature and match to a pending message
```

Bell's client uses Watson's address and the original login challenge to check the signature itself. It matches the address and message identifier against the ones it saved before sending. Bell sees `Awaiting receipt` change to `Confirmed` once those checks pass. I still rely on Watson's client to sign only after processing the message. I can't tell whether Watson read it.

### Retrying a message

If Bell loses his connection, I want him to be able to reopen Vayu without having to guess which messages to type again. I save up to 64 unconfirmed messages in his encrypted profile. I store the original encrypted bytes and the updated MLS state together so I can retry without encrypting the text a second time. On login Vayu retries them in order within each verified chat, including chats in the background. I can also use `/retry` while it's open.

There are two places a receipt can go missing.

- **On the way to the relay.** Watson's client saves the identifier and the updated conversation in one transaction. If the same bytes arrive again, it signs another receipt and skips displaying the text.
- **On the way back to Bell.** The relay keeps the latest 1,024 signed confirmations in memory for up to 14 days. When Bell retries, it can return the saved proof even if Watson has since gone offline. Both addresses and the identifier must match. If the proof is gone, the relay tries delivery again.

I use each client's own clock to remove pending messages and received identifiers once they're 14 days old. I check when opening the profile and when handling deliveries. That limits how long I can recover a missed receipt. It doesn't guarantee secure deletion.
