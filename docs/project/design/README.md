# Documented design

These are my initial choices for meeting the [analysis objectives](/docs/project/analysis/README.md#objectives-and-success-criteria). I will check them through prototypes before relying on them. The [milestone plan](/docs/project/plan.md) shows when I intend to build each part.

## Architecture and identity

The **client** will manage keys, encrypt messages and read them. The **relay** will route encrypted envelopes. I will start with two command-line clients and a local relay, using separate Rust modules.

```mermaid
flowchart LR
    subgraph sender["Sender's device"]
        compose["Write a message"] --> encrypt["Encrypt and authenticate"]
        senderKeys["Private keys stay here"] --> encrypt
    end
    subgraph server["Relay: not trusted with message contents"]
        route["Route encrypted envelopes"]
        queue["Temporary encrypted queue<br/>Added in Milestone 3"]
        route --> queue
    end
    subgraph recipient["Recipient's device"]
        decrypt["Verify and decrypt"] --> read["Read the message"]
        recipientKeys["Private keys stay here"] --> decrypt
    end
    encrypt -->|"Encrypted envelope"| route
    route -->|"Online delivery"| decrypt
    queue -->|"Delivery after reconnecting"| decrypt
```

Envelopes will carry ciphertext, routing details, delivery identifiers and expiry. The clients will authenticate the fields they rely on, subject to the envelope design described below. Private keys and readable messages will stay on clients.

Clients will create keys locally and register an opaque identifier with proof of key ownership. Contact names will stay local. Key replacement, collection and acknowledgement will require authentication and replay protection.

I will verify contact key fingerprints outside the relay through a trusted channel. Later key lookup must still warn about changed keys.

The local prototype will use a loopback connection. For the assessed remote workflow, my initial design is to reach the relay through a Tor onion service and prevent direct fallback when Tor is unavailable. This is intended to meet [objectives O11 and O12](/docs/project/analysis/README.md#objectives-and-success-criteria) in [Milestone 4](/docs/project/plan.md#milestone-4-anonymous-remote-messaging). I will check that the relay cannot see either client's originating IP and that the client makes no direct connection to the relay. The relay will still see the routing identifiers and the timing and size of the traffic it handles. I will minimise retained metadata and avoid logging secrets or contact details. [Tor onion services](https://support.torproject.org/tor-browser/features/onion-services/) · [Limits of onion routing](https://support.torproject.org/about-tor/security/attacks-on-onion-routing/)

## Encryption

Messages will be encrypted and decrypted by clients. Remote connections will use an authenticated encrypted transport. I will verify the configured onion service address. Any additional TLS layer will verify its certificate. I will use established libraries, secure randomness and authenticated encryption, rejecting invalid messages without falling back to readable text.

My initial choice is **Messaging Layer Security (MLS)** through [OpenMLS](https://docs.rs/openmls/0.9.0/openmls/) for two-client conversations. MLS is a documented messaging standard that supports starting a conversation when a recipient is offline. OpenMLS provides a Rust implementation, so I can use an established protocol while focusing on Vayu’s client and relay. I still need to check the integration through a prototype.

Identities will use signing keys and credentials containing opaque identifiers. Contacts will pin verified keys. Public [key packages](https://book.openmls.tech/user_manual/create_key_package.html) allow offline conversation setup; their private parts (ha funny) stay on the recipient's device.

MLS key-state changes need consistent ordering. Delayed messages need bounded retention of old keys, trading some [forward secrecy](https://book.openmls.tech/forward_secrecy.html) for delayed delivery. I will define limits alongside expiry. Relay access control and receipts remain Vayu's responsibility; I will not claim cryptographic deniability.


## Client storage

Each client will use a default profile directory, with an alternative location available when needed. Keys, contacts and conversation state will go in **SQLite encrypted with [SQLCipher](https://www.zetetic.net/sqlcipher/design/)**, unlocked through a hidden passphrase prompt. SQLite gives me a structured store, and SQLCipher protects its data at rest. This lets the client reopen its identity and conversation without requiring the user to manage individual key files. I will reject unencrypted SQLite and keep passphrases out of configuration, arguments and logs.

I plan to use OpenMLS's SQLite provider with SQLCipher. Non-secret settings will go in `config.toml`. The relay will initially hold state in memory and lose it on restart.

Old keys must be removed when no longer needed. Encryption does not prevent restoring an old database, so restored profiles will need fresh conversations. Secure deletion remains a limitation. Portable storage and memory-only operation remain optional and will need checks for logs, temporary files, swap and crash dumps.

## Milestone 1: the first exchange

I will first run two clients and a relay on the same machine. Both clients will remain online during this exchange. I will give each client a separate profile directory and manually exchange public contact information through a trusted channel. This lets me check the client and relay responsibilities before adding registration and offline queues in later milestones.

The exchange is designed to address objectives O01–O05 and O13 in my [analysis](/docs/project/analysis/README.md#objectives-and-success-criteria). The messages below describe my intended behaviour. The current Rust application is a starting point, so these steps and checks still need to be implemented.

### Phase 1: in-memory encrypted exchange

I will first check whether I can use OpenMLS to establish a two-client conversation before adding the profile store or relay. Each test client will own independent identity keys, key-package material and in-memory group state. I will use the `MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519` cipher suite supported by OpenMLS. The clients will exchange only public setup information and serialised protocol messages.

The sender will validate the recipient's key package against the expected public signing key, create a two-member group and pass the serialised Welcome to the recipient. The recipient will join using its own private key-package material and check the expected group members. Each client will then encrypt a known text message for the other and process the received bytes. The phase will finish when both messages are recovered correctly and the tests also reject a modified encrypted message, an unrelated client's attempt to join using the Welcome, and a mismatched expected contact key without displaying plaintext.

This is a local integration check. Contact verification will use known expected keys in the test. The user-facing fingerprint workflow, protected storage and relay are later phases. I will declare the compatible OpenMLS crates and provider through Cargo, retain the lockfile and record the version used. I will check formatting, Clippy, tests and Rustdoc, then note the outcome and any change needed to this design. No actual security properties will be claimed before they are tested.

### The parts I need

| Part | Responsibility |
| --- | --- |
| Command-line client | Create or open a profile, add and verify a contact, connect, send text and display received messages or errors. |
| Profile store | Protect each client's identity keys, contact records and MLS conversation state. |
| Messaging | Use OpenMLS to create and process key packages, group setup messages and encrypted application messages. |
| Local relay | Accept connections on the loopback interface and forward framed data to the intended connected client. It has no client private keys. |

Each client owns its own profile and OpenMLS state, even when both run on one computer. I will use the same Cargo project initially, with separate modules for these responsibilities. The client and relay need independently runnable entry points so I can start one relay and two clients for a demonstration. I will decide the final file names and command syntax while implementing them.

### Example command-line session

This is my proposed workflow for the first local exchange. Bell and Watson each run a client with a separate profile, and the relay runs in a third terminal. The commands and outputs are sketches for the design and are not implemented yet.

```text
Relay terminal
$ vayu relay
Relay listening on 127.0.0.1:7000
```

On first launch, each client offers to create a profile and asks for a passphrase using a hidden prompt. On later launches, it opens the existing profile and asks for its passphrase. The client remembers the profile location and relay address, so these do not need to be passed in each command.

```text
Bell's terminal                     Watson's terminal
$ vayu                              $ vayu
Create a new profile? y             Create a new profile? y
Choose a passphrase: [hidden]       Choose a passphrase: [hidden]
Connected to local relay.           Connected to local relay.
```

Each person chooses to share their contact invitation and transfers it through a trusted channel. They paste the other person's invitation into the client and give it a local name. The client displays the fingerprint, and the users compare it through the trusted channel before confirming it. A mismatch leaves the contact unverified.

```text
Bell's terminal                     Watson's terminal
> /share                            > /share
Invitation: <Bell-invitation>       Invitation: <Watson-invitation>
> /add                              > /add
Paste invitation: <Watson-invitation>  Paste invitation: <Bell-invitation>
Contact name: Watson                Contact name: Bell
Fingerprint: <Watson-fingerprint>   Fingerprint: <Bell-fingerprint>
Does it match? [y/N] y              Does it match? [y/N] y
Contact verified.                   Contact verified.
```

With both clients connected, Bell starts a conversation with Watson. The client creates the MLS group and sends the Welcome message through the relay. Watson's client verifies that the group contains Bell's confirmed key. Both users can then send text.

```text
Bell's terminal                     Watson's terminal
> /chat Watson                      Conversation request from verified contact Bell.
Conversation with Watson ready.     Conversation with Bell ready.
> Hello Watson                      Bell: Hello Watson
Relay accepted for forwarding.      > Hello Bell
Watson: Hello Bell                   Relay accepted for forwarding.
```

A relay confirmation reports acceptance for forwarding. It does not confirm that the other client received the message. If the relay is unavailable or Watson disconnects, Bell sees a failure or an unconfirmed result. If Watson's key changes, sending stops until Bell verifies the replacement. The exact commands and output will be checked during implementation.

### Contact invitation and local message envelope

The invitation will be a versioned, copyable text representation containing the public identifier, public signing key and a public MLS key package. It contains no private keys or message contents. The client will validate the format and the key package, check that its credential and signing key match the invitation, then display a deterministic fingerprint of that signing key for out-of-band verification. A malformed or mismatched invitation must not alter an existing verified contact.

The client will treat a normal key package as single use. It will create a fresh invitation for a new conversation when a previously shared package has been consumed or has expired. The recipient keeps the corresponding private key-package material in its protected profile. The exact text encoding and fingerprint format will be fixed after checking OpenMLS serialisation and usability. [OpenMLS key packages](https://book.openmls.tech/user_manual/create_key_package.html)

For the first local relay I will use a length-prefixed frame with a version, a frame type, an opaque destination identifier and an MLS payload. Setup frames carry the serialised MLS Welcome and application frames carry the serialised encrypted message. The relay uses the destination to forward the frame to a connected client. It rejects unsupported versions, malformed frames and frames exceeding a defined maximum before allocating or forwarding their payloads. The numeric maximum and byte encoding remain to be selected during implementation.

MLS authenticates its protected content, but the outer destination is visible to the relay and does not become authenticated automatically. The recipient must verify the expected contact and conversation before accepting a message. I will check how to bind any outer fields relied on by the client to authenticated data before treating changes to those fields as detectable. The relay's acceptance response means it accepted a valid frame for forwarding, not that the recipient accepted it.

### Setting up a conversation

I will use one MLS group per two-client conversation. The sender creates the group, adds the recipient using the verified key package, and sends the resulting MLS Welcome message through the relay. The recipient uses their own private key-package material to join and checks that the resulting group contains the expected verified contact before accepting the conversation. The relay forwards the serialised setup messages and does not decide whether a contact is trusted.

```mermaid
sequenceDiagram
    participant A as Sender client
    participant R as Local relay
    participant B as Recipient client
    Note over A,B: Exchange and verify public contact keys through a trusted channel
    B->>A: Share public MLS key package through the trusted channel
    A->>A: Validate package and match the verified contact key
    A->>A: Create group and add recipient
    A->>R: Send framed MLS Welcome for recipient
    R->>B: Forward Welcome
    B->>B: Join group and verify the expected contact
    A->>A: Encrypt message with OpenMLS
    A->>R: Send framed encrypted message for recipient
    R->>B: Forward encrypted message
    B->>B: Authenticate and decrypt before display
```

For this first exchange, each client has an active connection and the relay maps its local routing identifier to that connection. Public setup messages are protocol data, while application message contents must be encrypted before submission. The relay can observe the routing identifier, timing and size of the forwarded data. The Milestone 1 setup does not establish the later remote anonymity requirement.

### Sending and receiving

For a message, the sender selects a verified contact and enters text. The client asks OpenMLS to produce an authenticated encrypted application message, serialises it and sends it with the recipient's routing identifier. The relay checks that the frame is well formed and within its size limit, then forwards the payload to the connected recipient without decrypting it. I will choose and record the frame format and numerical size limit during implementation.

The receiving client checks that the message belongs to the expected conversation, lets OpenMLS authenticate and decrypt it, and only displays text after successful processing. A reply follows the same path in the other direction. Relay acceptance means the relay accepted a frame for forwarding. It does not prove that the recipient received or read it. Offline queueing and recipient acknowledgements will be designed and tested in Milestone 3.

I need to verify that any routing and delivery fields I rely on are bound to authenticated protocol data. MLS message authentication alone does not automatically authenticate an outer routing header. If that binding cannot be provided by the chosen protocol API, I will revise the envelope design before claiming that a changed header is detected.

### Errors and stored state

| Situation | Intended response |
| --- | --- |
| Incorrect passphrase or inaccessible profile | Report that the profile could not be opened. Keep the existing profile intact. |
| Unverified contact, changed key or invalid key package | Explain the problem and block conversation setup or sending until verification succeeds. |
| Malformed frame, wrong conversation or modified ciphertext | Reject the input and show no message text. Do not report recipient acceptance. |
| Recipient disconnected or relay unavailable | Report a delivery failure or an unconfirmed result. A lost relay response is not proof that the frame was never accepted. |
| Failure while storing changed MLS state | Stop the operation and report the error. Do not continue using state that may be inconsistent. |

The protected profile needs the identity signing key, verified contact keys, private key-package material and MLS group state. OpenMLS stores sensitive group state through its configured storage provider, so I must protect both its confidentiality and integrity. I will use SQLCipher for the persistent profile and verify that a wrong passphrase cannot open it. The implementation must preserve consistent state when storing an update or sending fails. I will check the provider's transaction behaviour before claiming crash-safe recovery. [OpenMLS storage requirements](https://book.openmls.tech/user_manual/persistence.html)

### Checks for the first implementation

- Start two clients with separate profiles and no personal registration details, then verify their public keys through the manual exchange.
- Send a known message in each direction through the relay and check that each intended recipient receives the correct text. Inspect the relay's message payloads and confirm that it has no client private keys.
- Change an encrypted message and attempt to process it as an unrelated client. Both attempts must be rejected without displaying the message.
- Replace a previously verified contact key and confirm sending is blocked until the user verifies the replacement.
- Reopen a profile using the correct passphrase and continue a conversation. Check that an incorrect passphrase fails and leaves the profile intact.
- Disconnect a recipient and stop the relay in separate checks. Confirm the sender receives a clear failure or unconfirmed status.

These are planned checks, not test results. The first OpenMLS prototype will establish whether the two-client group setup and message flow work with the library. I will update this design with the actual choices and results as the implementation develops.

## Offline delivery

In Milestone 3, the relay will queue encrypted messages for up to 14 days from acceptance, removing them sooner after authenticated recipient acknowledgement. At 14 days the message expires and is no longer available for collection. Duplicate records will have bounded lifetimes. I chose 14 days to allow a recipient to be offline for two weeks while limiting how long the relay retains ciphertext. I will use a controlled clock to test the expiry boundary.

```mermaid
sequenceDiagram
    participant A as Sender
    participant R as Relay
    participant B as Recipient
    A->>A: Assign a message identifier and encrypt once
    A->>R: Submit encrypted envelope
    R-->>A: Confirm queue acceptance
    Note over R,B: Recipient is offline#59; relay retains ciphertext until expiry
    B->>R: Reconnect and authenticate a poll
    R-->>B: Return queued envelope
    B->>B: Verify, decrypt and accept#59; suppress duplicates
    B->>R: Authenticate acknowledgement
    R->>R: Remove queued copy
    Note over A,B: A relay receipt alone does not prove recipient acceptance
```
