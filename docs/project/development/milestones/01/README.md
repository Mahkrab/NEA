# Milestone 1 development

## Phase 1: in-memory encrypted exchange

I started with a small demo to see if Bell and Watson could set up an encrypted conversation and send a message each. Both clients ran in the same process and kept their state in memory. I gave them each other's public signing keys directly to stand in for the contact checks a user would do later. The snippets and results below are from the `milestone-01-phase-01` version.

### The client

The [`Client`](/Vayu/src/client.rs) owns a provider, signing key, credential and optional group. The provider holds that client's private key-package material and group state. The type permits one conversation per client.

```rust
pub(super) struct Client {
    provider: OpenMlsRustCrypto,
    signer: SignatureKeyPair,
    credential: CredentialWithKey,
    group: Option<MlsGroup>,
}
```

`Client::new` creates a signing key and a random opaque identifier. `key_package` returns public package bytes while the provider keeps the private material. I use OpenMLS and its Rust cryptographic provider for the MLS protocol and cryptographic operations. Vayu is responsible for checking which contact it intends to trust.

### Checking the contact

Before creating a group, `invite` deserialises and validates the recipient's key package, checks the cipher suite and compares its signing key with the expected contact key.

```rust
let package = KeyPackageIn::tls_deserialize_exact(key_package)?
    .validate(self.provider.crypto(), ProtocolVersion::Mls10)?;
if package.ciphersuite() != CIPHERSUITE {
    return Err("The key package uses an unexpected cipher suite".into());
}
if package.leaf_node().signature_key().as_slice() != expected_key {
    return Err("The key package signing key does not match the verified contact".into());
}
```

The inviter creates a two-member group and sends a serialised Welcome. The recipient stages it using its own provider, then checks the group has two members, contains its own signing key and was sent by the expected contact. Only after those checks does it accept the group. The Welcome includes the ratchet tree so the recipient can inspect its members.

### Exchanging messages

Once both clients have joined, `encrypt` asks OpenMLS to create an application message and serialises it. `receive` checks that the incoming message is a private application message, then passes it to OpenMLS for authentication and decryption before converting the result to text. [main.rs](https://github.com/Mahkrab/NEA/blob/milestone-01-phase-01/Vayu/src/main.rs) sends one messagve in each direction and checks the recovered text before displaying it.

```rust
let message = group.create_message(&self.provider, &self.signer, text.as_bytes())?;
Ok(message.tls_serialize_detached()?)
```

### Running and checking the exchange

I checked this version on Linux on 3 December 2026 with Rust `1.98.1`. The direct dependencies are `openmls` `0.9.2`, `openmls_basic_credential` `0.6.0` and `openmls_rust_crypto` `0.6.0`. [Cargo.lock](/Vayu/Cargo.lock) records the resolved versions.

From the repository root, I ran:

```zsh
cd Vayu
cargo run --locked
cargo fmt --all -- --check
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --locked --document-private-items
```

The demonstration printed the expected messages received by Watson and Bell. Formatting, Clippy and Rustdoc passed. All five tests passed.

| Check | Observed result |
| --- | --- |
| Exchange in both directions | Each client recovered the expected text. |
| Modified ciphertext | The recipient rejected the altered message and then recovered the original. |
| Unrelated client joining | The unrelated client could not join using the recipient's Welcome. |
| Unexpected recipient key | The sender rejected a key package with a different signing key. |
| Unexpected sender key | The recipient rejected a Welcome from a different sender. |

The [client tests](/Vayu/tests/unit/client.rs) exercise the failure cases and the exchange test at `Vayu/tests/unit/exchange.rs` in `milestone-01-phase-01` checks both received messages. At the end of this phase I could exchange messages in memory. The next step was to make the profiles survive a restart.

## Phase 2: protected profiles and verified contacts

In Phase 1, Bell and Watson lost their identities and conversation as soon as the demo closed. In this phase I gave each of them a profile they could unlock again. Each profile has a `profile.db` file that holds the identity, the keys needed to join a conversation, the current conversation and the list of verified contacts. [Profile code](/Vayu/src/profile.rs)

### Keeping the profile on disk

I used SQLCipher to encrypt the database with a passphrase. I check that SQLCipher is available before writing anything, because plain SQLite can ignore settings it does not recognise. I then try to read the database schema so SQLCipher actually checks the passphrase. When I create a profile, I build it in a temporary file first. I move it into place once the database is ready. If a profile already exists there, I leave it alone.

OpenMLS and Vayu use the same database connection. That lets me save changes to the conversation in one transaction. I reserve the write lock before reading the conversation so two open handles cannot both use the same old message state. In the example below, the result only leaves the function once the save succeeds. That matters when receiving a message because a failed save should leave me able to retry it. [Storage code](/Vayu/src/profile/store.rs)

```rust
let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
let output = operation(&tx)?;
tx.commit()?;
Ok(output)
```

This also helped when testing invitations. OpenMLS uses the one-time key package before Vayu finishes checking who sent the Welcome. If Vayu rejects the sender, the transaction undoes that change so the user can still accept the same Welcome under the right verified contact.

### Checking a contact's key

I use a fingerprint of the contact's public signing key so it can be compared through a trusted channel. Once I've checked the fingerprint, Vayu can remember the key under a local name. If a different key turns up later, Vayu keeps the old key and blocks the conversation until I check it again. The warning survives a restart. Verifying the original key lets me carry on, while verifying a replacement means setting up a new conversation. [Contact code](/Vayu/src/profile/contacts.rs)

I gave cases like an unverified contact and a changed key their own error names. The interface can use those names to decide what to tell the user. I kept the messages shown to the user simple, particularly when the database cannot be unlocked. [Error code](/Vayu/src/error.rs)

### What I checked

I ran the following from `Vayu/` on WSL2 Ubuntu 24.04 with Rust 1.98.1. This build used OpenMLS 0.9.2, `openmls_sqlite_storage` 0.3.0 and `rusqlite` 0.37.0 with bundled SQLCipher 4.6.1.

```zsh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --no-default-features
RUSTDOCFLAGS='-D warnings' cargo doc --locked --no-deps --document-private-items
cargo run --locked
```

The demo printed both expected messages. Formatting, Clippy and Rustdoc passed. There were 16 passing tests in the normal build and five with the default features turned off. In the second build, I checked that plain SQLite could neither create nor open a Vayu profile.

- I reopened both profiles and carried on the conversation with the same identities. An old message was rejected when I tried to receive it again.
- A wrong passphrase and an attempt to create a second profile in the same place left the existing file unchanged. A connection without the key could not read the schema, and the test contact name did not appear as plain text in the file.
- A changed contact key blocked sending even after a restart. After verifying the replacement key I could start a new conversation.
- When saving a group failed, the partial database changes were undone. When saving a received message failed, Vayu returned no message text and I could retry the original message.

I kept this phase to one conversation per profile. The demo still supplies the passphrases and passes the invitations between the two clients. I'll move that into the command-line workflow in a later phase. The running app can read an unlocked profile. I have yet to test what happens after a power cut, restoring an older backup, or running on other platforms, and I haven't tested secure deletion.

## Phase 3: forwarding through a local relay

I gave Bell and Watson separate TCP connections to a relay on `127.0.0.1`. They still use protected profiles and exchange their public signing keys and Watson’s public key package directly. Bell now sends the MLS Welcome through the relay, and both clients use it to send encrypted messages. The relay looks up the destination connection by its routing ID and forwards the bytes. The clients check who they are talking to and handle the MLS messages themselves. [Relay code](/Vayu/src/relay.rs)

TCP gives me a stream of bytes, so I put a four-byte big-endian length at the start of each frame. The frame then has a version byte, a type byte, an eight-byte routing ID and the payload. I capped the payload at 64 KiB. That fits the two-person Welcome and the demo messages comfortably and bounds the memory used to read a single frame. The relay checks the declared length before allocating the payload buffer. [Frame code](/Vayu/src/relay/frame.rs)

I ran `cargo run --locked` from `Vayu/` and saw Watson and Bell print the expected text. My loopback tests checked that the bytes arrived unchanged in both directions, that invalid and oversized frames were rejected, and that a disconnected recipient was reported while the sender could keep using the relay. I also sent an altered ciphertext. The relay accepted it for forwarding, but Watson’s client rejected it and could still decrypt the original. [Loopback tests](/Vayu/tests/relay.rs)

The routing ID and frame type are visible to the relay and sit outside MLS authentication. An acceptance response tells me the relay wrote the frame to the destination socket. Whether the recipient decrypted or read it is still unknown. This is a same-process demo with real loopback connections. The interactive CLI, authenticated mailboxes, offline queueing and remote anonymity are for later phases.

## Phase 4: interactive command-line exchange

I replaced the fixed Bell and Watson demo with an exchange that two people can run themselves. One terminal runs the local relay and two others run separate clients. Each person creates or unlocks a protected profile, checks the other person's fingerprint, then types their own messages. The [command-line example](/docs/project/design/README.md#example-command-line-session) shows the full exchange using the installed `vayu` command.

### From invitation to conversation

I wanted the two clients to share setup information without moving private key files around. I added `/share` to print an invitation that contains the public key package and the current connection's route. With `/add NAME`, the client checks the invitation before offering to verify the key. It compares the fingerprint I enter against the one calculated from that key. Entering the wrong fingerprint cancels verification. If the key already matches a verified contact, I can refresh the route without typing the fingerprint again. [Invitation code](/Vayu/src/invitation.rs)

While trying the CLI, copying the whole `Invitation:` line caused an invalid invitation error. The client now accepts that line as well as the token by itself. The fingerprint is still entered separately when requested. [Terminal session](/Vayu/src/cli/session.rs)

### Handling relay feedback

I wanted incoming messages to appear while the client waits for input. A background reader separates incoming payloads from responses to my own sends. The session owns the profile and handles each event in turn. It waits for one relay response per send, so the displayed status belongs to that submission. [Relay connection](/Vayu/src/cli/link.rs)

When the relay reports that the recipient is unavailable during setup, I can try again without creating a new local conversation first. A lost response leaves acceptance uncertain. The sender may keep the group because the recipient may already have received the Welcome. The CLI shows relay acceptance for forwarding, and the recipient's client separately checks the Welcome or decrypts the message.

### What I checked

The terminal test runs the normal Vayu executable in three separate processes and checks what the clients display. It uses temporary profiles and a relay port chosen by the operating system. [CLI tests](/Vayu/tests/cli.rs)

| Check | Observed result |
| --- | --- |
| Create and unlock a profile | The passphrase was hidden, and an incorrect one prevented the client from opening the profile. |
| Add a contact | A mismatched fingerprint stopped verification. A modified invitation was rejected. Both a bare token and a labelled invitation line worked with the correct fingerprint. |
| Start the conversation and send | An unavailable route was reported. With the current route the clients could set up the conversation and exchange messages in both directions. |
| Reopen a profile | The fingerprint and saved conversation were retained. Messages worked again after refreshing the routes. |
| Stop the relay | The clients reported the lost connection and exited. |
| Run without SQLCipher | The client refused to create a profile and left the directory empty. |

From the repository root I checked the two builds with:

```zsh
cargo test --locked --manifest-path Vayu/Cargo.toml
cargo test --locked --manifest-path Vayu/Cargo.toml --no-default-features
```

The CLI handles one active conversation per profile and both people need to be connected for delivery. Reconnecting changes the route, so the users need to exchange fresh invitations before sending again. The relay still runs on loopback, and receipt confirmation and offline delivery remain open.

## Phase 5: testing the local messenger

### A warning that didn't stop me sending

For [O05](/docs/project/analysis/README.md#objectives-and-success-criteria), I ran `/add Watson` during a chat and pasted an invitation from a third profile. Vayu warned me that Watson's key had changed. I pressed Enter to cancel verification and sent another message. The original Watson still received it. I expected Vayu to block the send until I'd checked which key to trust.

The [profile test](/Vayu/tests/profile.rs) checked that a change blocked sending, even after a restart. The terminal test only checked for a warning. In the [Phase 4 code](https://github.com/Mahkrab/NEA/blob/51a8bf3bc757aa216e792a63c19898a83912daf6/Vayu/src/cli/session.rs#L217-L228), `/add` read the saved key and printed a warning without recording the change.

I added a [terminal test](/Vayu/tests/cli.rs) to repeat those steps. The next send printed `Relay accepted for forwarding.` I changed [`/add`](/Vayu/src/cli/session.rs) to run the [profile's existing check](/Vayu/src/profile/contacts.rs) before asking for a fingerprint.

```diff
- match self.profile.verified_contact_key(&name) {
+ match self.profile.check_contact_key(&name, invitation.public_key())? {
```

The profile now keeps the original key and saves the warning. On the next run the send failed with `Contact key has changed and needs verification`. The warning survived a restart. I could verify the original key and carry on, or verify the replacement and start a new conversation. [Test results](/docs/project/testing/README.md#milestone-1-local-messaging)
