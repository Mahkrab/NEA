# Milestone 1 development

## Phase 1: in-memory encrypted exchange

I built a small exchange to check how two independent clients can establish a conversation with OpenMLS. Bell and Watson each have their own in-memory client and exchange public setup information and serialised messages. The demonstration runs in one process, with no relay or persistent profiles. The expected public signing keys are supplied directly by the program as stand-ins for keys verified through a trusted channel.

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

Once both clients have joined, `encrypt` asks OpenMLS to create an application message and serialises it. `receive` checks that the incoming message is a private application message, then passes it to OpenMLS for authentication and decryption before converting the result to text. [main.rs](/Vayu/src/main.rs) sends one message in each direction and checks the recovered text before displaying it.

```rust
let message = group.create_message(&self.provider, &self.signer, text.as_bytes())?;
Ok(message.tls_serialize_detached()?)
```

### Running and checking the exchange

I checked the current implementation on Linux on 3 December 2026 with Rust `1.98.1`. The direct dependencies are `openmls` `0.9.2`, `openmls_basic_credential` `0.6.0` and `openmls_rust_crypto` `0.6.0`. [Cargo.lock](/Vayu/Cargo.lock) records the resolved versions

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

The [client tests](/Vayu/tests/unit/client.rs) exercise the failure cases and the [exchange test](/Vayu/tests/unit/exchange.rs) checks both received messages. These results cover the in-memory exchange. Contact verification by a user, protected profiles, relay delivery and remote anonymity remain to be implemented and tested in later phases.
