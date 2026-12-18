# Analysis

## Problem description

I am building Vayu as an encrypted, delay-tolerant messenger, with journalists, whistleblowers and "spies" in mind. I want people to exchange end-to-end encrypted messages without giving the service their name, phone number or email address, even when they connect at different times. The relay must be unable to read their messages.

### Historical background

The need to protect a message has been a staple of human communication for centuries, the issues of privacy and security have existed long before the concept of computers, and the internet, and have only become more complex and prevelant with the rise of digital communication. 

The ideas of the "right to privacy", and the continued development of encryption and secure communication methods have been a constant struggle between those who wish to protect their communications, and those who witsh to intercept.

The earliest known use of encryption was in the 600BC. It worked by reversing the alphabet, so the first letter swaps with the last, the second with the second to last, and so on. In Hebrew, this pairs Aleph (A), and Beth (B), with Shin (Sh), giving the cipher its name "Atbash". Historically it is most famous for its use in the biblical book of jeremiah, where it was used to disguise the names of Babylonian kings. 

100 years later, the famous Caesar cipher, which is a simple letter substitution cipher, was used by Julius Caesar to protect his private letters. 

By the Second World War, the Enigma machine was used by the Germans to encrypt their communications. The machine used a series of rotors to create a complex substitution cipher, which at the time was thought to be unbreakable. in 1940, Alan Turing and his team at Bletchley Park were able to rbeak the enigma code, by using a guessed piece of the original message, known as a *crib*, to rule out impossible rotor settings. 

In 1977, Ron Rivest, Adi Shamir and Leonard Adleman described the system known as RSA. It allowed someone to publish an encryption key, while keeping the corresponding decryption key private. This addressed the difficulty of giving a sender a way to encrypt a message without first sharing a secret key through a secure channel. 

Phil Zimmermann brought these ideas to personal email with the release of Pretty Good Privacy (PGP) in 1991. In [*Why I Wrote PGP*](https://www.philzimmermann.com/EN/essays/WhyIWrotePGP.html), he argued for ordinary people's ability to protect private conversations, including communication with political dissidents. His comparison between an encrypted email and a letter inside an envolope makes the purpous clear: wanting privacy does not make a conversation suspicious. 

For Vayu, this history connects the mathematics of encryption with the practical problem of communicating privately. I want to use established cryptography, while also addressing contact verification, delivery and usablity.

### Intended users

I have journalists and confidential sources in mind, as they rely on private, anonymous communication. This client also needs to utilise the delay tolerance of a messenger, for example a journalist and a source might connect briefly at different times of day.. A message sent during one person's connection should remain avaliable for the other person to collect later. This is an intended use case which i will use to guide the design and testing. 

My aim is for users to communicate anonymously with respect to the relay. That means the service must be able to route messages without collecting personal details or seeing the user's originating IP address. Users also need a way to recognise the same contact across conversations, so the service may handle a persistent identifier. I have set out [what this protects and what remains visible](/docs/project/analysis/README.md#scope-and-assumptions).

These users also need a way to establish who they are communicating wivth. Encrypting a message is only useful if it is encrypted for the intended persons's key. I therefore need to consider contact verification alongside protecting message contents.

Choosing this intended user group allows me to focus on a specific set of requirements, which will be easy to incrementally implement. This is outlined in the project [plan.md](/docs/project/plan/README.md).

### Communication and delivery

The main challange is combining provate communication with delayed delivery. The rela needs enough information to route a message, and eventually to hold it while the recipient is offline, without needing access to its contents. I will need to distinguish temporary storage for delivery from a permanent  record of conversations. 

Interrupted connections also make delivery uncertain. A sender might rery because a connection closes before a recipient arrives, or a recipient might receive the same message more than once. I want Vayu to be able to handle these situations without silently losing accepted messages or showing repeated copies as new messages. The user should be able to distinguish a message accepted by the relay from one acknowledged by the recipient.

## Investigation

### How I researched the problem

I used developer's documentation to compare how existing software handles registration, contact verification, message delivery and information visible to the service. I focused on a journalist and a source who may connect at different times and want to communicate without giving the service personal details. The comparisons below record what the products describe.  

### Pre-Existing software

There are multiple services and software packages that achieve a similar goal to Vayu, each with their own drawbacks and limitations. I will use these examples as references to industry standard techniques, methods, and practices.

| Name | Description | Licenseed? | Encryption | Platform | Language | Phone-number required? | Email required? | Issues |
|------|-------------|---------|------|------------|----------|----------|-----------------------|----------------|
| [Signal](https://signal.org/) | General-purpose private messenger with end-to-end encrypted messages and calls. | Open source (AGPL-3.0) | End-to-end encrypted by default | Android, iOS, Windows, macOS, Linux | Java, Kotlin, Swift, TypeScript, C++ | Yes | No | Requires a phone number at registration, which conflicts with Vayu's requirement to collect no personal details. |
| [Briar](https://briarproject.org/) | Messenger designed for activists, journalists and others who need communication resilient to surveillance or internet outages. | Open source (GPL-3.0) | End-to-end encrypted | Android | Java | No | No | Direct synchronisation requires overlapping availability. |
| [Session](https://getsession.org/) | Private messenger using account IDs, onion-routed requests and decentralised storage for offline messages. | Open source | End-to-end encrypted | Android, iOS, Windows, macOS, Linux | C++, Kotlin, Swift, TypeScript | No | No | Uses its own decentralised network and protocol. |
| [SecureDrop](https://securedrop.org/) | Whistleblower submission system for news organisations to receive documents and communicate with anonymous sources. | Open source (AGPL-3.0) | Encrypts submissions in transit and at rest | Web; self-hosted by news organisations | Python | No | No | Designed for submitting material to a newsroom, rather than general-purpose messaging. |
| [GlobaLeaks](https://globaleaks.org/) | Software for organisations to run secure whistleblowing and reporting platforms. | Open source (AGPL-3.0) | Encrypted submissions and protected access | Web; self-hosted | Python | No | No | Focuses on reporting cases to an organisation, not ongoing private conversations. |
| [WhatsApp](https://www.whatsapp.com/) | Widely used general-purpose messaging service with private messages encrypted by default. | Proprietary | End-to-end encrypted by default for personal messages | Android, iOS, Windows, macOS, Web | C++, Java, Kotlin, Swift, TypeScript | Yes | No | Requires a phone number and is a centralised commercial service. |

I will use these examples to examine identity requirements, contact verification, offline delivery, encryption standards, and retained information, in detail. This makes the presence of many open-source applications increasingly useful, as I am able to examine their source, and understand how Vayu will tackle the challanges they have solved, and to be able to combine ideas from different services to achieve my specificationd. 


### Signal

Signal is a useful comparison because it combines encrypted messageing with clear information about contac verification and message delivery. It [requires a phone number to register](https://support.signal.org/hc/en-us/articles/360007318691-Register-a-phone-number), although users can control whether people see that number. This is different from my aim for Vayu, as I do not want a phone number, or email to be used as a requirement to register to the service. 

Signal lets users compare a  [safety number](https://support.signal.org/hc/en-us/articles/360007060632-What-is-a-safety-number-and-why-do-I-see-that-it-changed) with a contact, ideally in person or through another trusted channel. It warns when the number changes, and a previously verified number must be approved again before sending a new message. A matching number helps check the connection to a contact, but it does not by itself prove that the person is who they claim to be. For Vayu, I will use this as a reason to show contact fingerprints, record whether they have been verified and warn about a changed key. Users will need a trusted way to compare keys.

Signal also distinguishes [sent, delivered and read](https://support.signal.org/hc/en-us/articles/360007320751-How-do-I-know-if-my-message-was-delivered-or-read) messages. A sent message has reached the service, whearas delivery means it has reached the recipients device; A read receipt depends on the users settings. Signal temporarily [queues encrypted messages](https://support.signal.org/hc/en-us/articles/5532268300186-Disappairing-Messages-with-a-Linked-Device) for offline devices. This distinction matters for Vayu because the recipient may be offline when the sender connects. The sender needs to know whether the relay has accepted the message and whether the recipient’s client has since confirmed receipt.v

### Briar 

Briar is relevant to my intended users as it is designed for private communication without a central messaging server. Its [manual](https://briarproject.org/manual/) describe direct synchronisation over Bluetooth or WiFi when the internet is navaliable, and over Tor when it is avaliable. For ordinary direct synchronisation, a private message is delivered when both can connect.d

Briars approach reduces rliance on a central service and can work without an internet connection. In contrast, my initial Vayu design uses a relay, which is simpler for me to develop and will be able to hold messages temporarily for an offline recipient. This introduces a dependency on that relay: if it is unabvaliable, users cannot rely on it to route or collect messages. Direct peer messaging is planned to be an optional extension of Vayu. 

Briar allows contacts to exchange links remotely or scan one another's codes in person. Its [explanation of remote contacts](https://briarproject.org/news/2019-briar-1.2-released-remote-contacts/) makes clear that users must check who suppplied a link: an attacker can impersonate a contact if both sides accept the wrong links. This reinforces the need for Vayu to explain verification rather than treating an exchanged identifier as proof of identity. Briar's use of Tor raises a separate question for Vayu. Even if I avoid collecting names and phone numbers, a direct connection would still expose the client's IP address to the relay. The relay may also observe identifiers, connection times and traffic patterns. [Briar manual](https://briarproject.org/manual/)

### Session

Session is a closer comparison for pseudoanonymous, delayed messaging. Its [litepaper](https://getsession.org/litepaper/pdf) describes an account ID generated from a public/private key pair rhout a requiring personal information at registration. The public ID is used to contact the user. This shows that a service can route contact requests without asking for a phone number or email address, although an ID alone does not tell a user who controls it. Vayu will similiarly use an opaque identifier and seperate contact verification, rather than assuming that an identifier proves a real-world identity. 

Session uses a ditributed network to store ad route messages when recipients are offline. Its [network description](https://www.getsession.org/blog/introducing-the-session-network-page) explains that a group of nodes, called a swarm, stores messages for an account. Copies across several nodes provide resiliience if one is unavaliable. Session's litepaper also describes onion routing to limit what individual nodes learn about a message's route.

### How the services store information

Where information is stored matters as much as how it is sent. A message may need to wait for an offline recipient, while keys and contact records need to survive when a user closes the app. I looked at what the services retain on the user's device and what they leave with a service.

| Service | Storage approach | What I can learn from it |
| --- | --- | --- |
| Signal | Signal says it stores an encrypted database on the phone, and keeps message history on the user's devices. It also keeps a temporary encrypted delivery queue for each offline device. [Local database](https://support.signal.org/hc/en-us/articles/360007062172-Signal-Permissions-OS-Notification-Settings) · [Delivery queue](https://support.signal.org/hc/en-us/articles/5532268300186-Disappairing-Messages-with-a-Linked-Device) | The client's saved information and the service's temporary delivery queue serve different purposes. Vayu will need to protect both, even though only the client should be able to read the message. |
| Briar | Briar says an account is stored on the device, encrypted with the user's password. It can also place encrypted messages on a USB stick or SD card for someone to carry to a recipient. [Account storage](https://briarproject.org/quick-start/) · [Removable media](https://www.briarproject.org/news/2021-briar-1.4-released/) | A password-protected local profile could keep Vayu's identity and contact information between sessions. Briar's removable media also shows a possible way to move encrypted information, although that alone does not ensure an operating system makes no other copies. |
| Session | Session describes groups of network nodes storing messages for an account, so a recipient can collect them later. [Session network](https://www.getsession.org/blog/introducing-the-session-network-page) | Copies on several nodes may help if one is unavailable, but add complexity. A single relay is a manageable starting point for Vayu. |
| SecureDrop | Submissions are encrypted on its application server and stored there for journalists to collect. SecureDrop notes that a submission can reach server memory in plaintext before it is encrypted, unless the source encrypts it first. [SecureDrop workflow](https://docs.securedrop.org/en/stable/what_is_securedrop.html) · [Storage and memory](https://docs.securedrop.org/en/latest/appendices/faq.html) | Encryption on disk does not by itself stop a running server from seeing plaintext. For Vayu, the sender must encrypt message contents before they reach the relay. |

For Vayu, I need the client to keep its private identity keys, verified contacts and conversation state between sessions. A password protected local database is one way to organise and protect those records. An unlocked client still needs access to its data while it runs, so protecting a saved file still does not protect a compromised device.


### Findings for Vayu

| Finding | What Vayu needs | Draft objectives |
| --- | --- | --- |
| Signal's status indicators distinguish reaching the service from reaching the recipient. | Show relay acceptance and recipient confirmation as separate states. | O08 |
| Signal's safety numbers and Briar's contact exchange show why a routing identifier is insufficient for contact verification. | Give people a way to verify a contact key and detect later changes. | O04, O05 |
| Signal's queue and Session's distributed storage show different ways to deliver messages when connections do not overlap. | Deliver encrypted messages after reconnection, bound their lifetime and handle retries. | O06, O07, O09 |
| Session describes account IDs without personal registration details. Briar and Session use network protections in addition to account identifiers. | Avoid personal registration data and hide the client's originating IP from the relay in remote use. | O01, O11, O12 |
| The intended users need to communicate without trusting the relay with their messages. | Keep readable content and decryption keys on the clients, and reject messages that fail authenticationr | O02, O03 |

## Scope and assumptions

I want a journalist and a source to exchange private text messages without revealing their real world identities to the service, even if they connect at different times.

- **Message privacy.** All message content is encrypted end to end. The relay handles ciphertext and has no message decryption keys.
- **Delay tolerance.** A recipient can collect an accepted message for up to 14 days after the relay accepts it. The relay removes it sooner after an authenticated recipient acknowledgement. I intend to operate the relay continuously and keep its queue in memory. A restart or failure loses the queue, so delivery after a restart is outside the initial scope.
- **Anonymity.** Users supply no names, email addresses, phone numbers or other personal registration details. In the assessed remote workflow, the relay cannot see a client's originating IP address. The client stops if the anonymity transport is unavailable.

Anonymity is scoped to what the service learns in that workflow. A persistent identifier can link activity across sessions, and the relay can still observe routing information, timing and message sizes. I am assuming the client devices are trustworthy. A compromised device, information a person reveals to a recipient, and an observer that can correlate traffic at both ends are outside the assessed threat model.

Distributed relays, direct peer messaging, portable storage and reduced reliance on libraries are optional extensions. I will treat portable storage and avoiding writes to the system disc as separate from the core anonymity goal.

### Using more than one chat

If a journalist is writing to one source when another gets in touch, they need to know who will receive their reply. An incoming message shouldn't change the recipient or interrupt what they're typing. They also need to tell whether the relay is holding a message or the other person's device has received it.

I found adding a contact awkward myself. I had to remember which details to exchange, what to check and who should start the chat. I want someone opening Vayu for the first time to be able to work that out from the prompts.

## Modelling the problem

I am modelling a conversation where the sender and recipient may be online at different times. The relay is available to accept a message while the recipient is offline. The recipient can collect it within 14 days of relay acceptance. The relay is intended to run continuously. Its initial in-memory queue is lost if it stops or restarts.

| Event | What it means to the sender | What the recipient can do |
| --- | --- | --- |
| No confirmation from the relay | Acceptance is unconfirmed. A timeout may mean the confirmation was lost. | Collect the message later if the relay already accepted it. |
| The relay confirms acceptance | The relay has accepted the message. | Collect it when connected, before expiry. |
| The recipient's client confirms receipt | The recipient's client has accepted the message. | Read the message on their device. |
| The queued message expires | The relay can no longer deliver that copy. | Ask the sender to send it again if needed. |

The model distinguishes a confirmed receipt from a person reading the message. It also shows why a retry may produce a duplicate. I will use this model to check the design of delivery states, retries and expiry.

| Party | Information needed for its role |
| --- | --- |
| Sender | Message text, the intended contact and the state of delivery. |
| Relay | The information it needs to route a delivery, its encrypted contents and its expiry. |
| Recipient | The message text after verification and enough information to recognise the verified contact. |

This model describes the workflow and information needs. The [design](/docs/project/design/README.md) describes the proposed message flow and how the clients and relay will implement it.

## Objectives and success criteria

These are my draft objectives for the [assessed scope](/docs/project/analysis/README.md#scope-and-assumptions). The [investigation](/docs/project/analysis/README.md#investigation) shows where the initial requirements came from. I still need to confirm the scope and acceptance conditions through dialogue and practical checks.

| No. | Objective | Proposed success check |
| --- | --- | --- |
| O01 | Create a messaging identity without personal registration details. | Set up and use two new identities without supplying names, phone numbers, email addresses or another personal account. |
| O02 | Exchange end-to-end encrypted text through the relay. | Send a known message in each direction. The intended client recovers the exact text. Inspect the relay interface and state for ciphertext only in the message payload and the absence of message decryption keys. |
| O03 | Reject tampered messages. | Change bytes in a valid encrypted message and check that the recipient displays no plaintext and sends no receipt for it. |
| O04 | Let users verify a contact key through a trusted channel. | Compare the expected key fingerprint and check that the client records the confirmed contact as verified. |
| O05 | Block sending to a previously verified contact after an unexpected key change until the replacement is verified. | Substitute a different key, check the warning and blocked send, then verify the replacement and check sending resumes. |
| O06 | Deliver an accepted message to an offline recipient who reconnects within 14 days of relay acceptance. | Disconnect the recipient, send and confirm acceptance, then reconnect the recipient with the relay still running and recover the text. |
| O07 | Remove queued ciphertext when the recipient confirms receipt or 14 days after relay acceptance. | Test acknowledgement and expiry separately. Check delivery immediately before 14 days and rejection at 14 days using a controlled clock, then confirm the envelope is removed from the queue. |
| O08 | Distinguish relay acceptance from recipient confirmation. | Check the sender's status while the recipient is offline and after an authenticated receipt. Also check that a failed transmission with no confirmation does not show as accepted. |
| O09 | Show a retried delivery at most once for the same message. | Interrupt a delivery confirmation, retry the same delivery and check that the recipient sees one message. |
| O10 | Restrict mailbox collection and acknowledgement to the authorised client. | Attempt to collect or acknowledge a message as a different identity and verify that the message remains available to the intended recipient. |
| O11 | Hide the client originating IP addresses from the relay in the remote workflow. | Use two separate networks. Inspect relay inputs and logs to verify they lack the clients' originating IPs, and confirm that the clients do not send those addresses in application data. |
| O12 | Stop remote messaging if the anonymity transport is unavailable. | Disable that transport, try connecting and sending, and verify that no direct relay connection occurs. |
| O13 | Protect saved client keys and conversation state. | Reopen a profile with the correct passphrase and continue an exchange. Try an incorrect passphrase and verify that the profile stays locked and intact. |
| O14 | Make it easy to add a contact, switch chats and see who will receive a message. | Verify two contacts and send a different message to each. Check the recipient shown above the draft and the text each contact receives. Switching back should restore the draft. An incoming message must leave the draft and recipient unchanged. Queued and confirmed messages should have distinct labels. |
