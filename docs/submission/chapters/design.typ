#import "../template.typ": *
#chapter[Documented design]
#section[The client and the relay]
#intro[I started with two clients and a relay on the same machine. Moving the relay onto my Raspberry Pi introduced a problem. A direct connection would tell the relay where each client was connecting from.]

#fig([The remote route. Each client uses its own Tor service. The relay sees a connection from the local Tor process on the Pi. The two clients can connect at different times.])[
  #grid(columns: (1fr, 1fr), gutter: 9pt,
    panel([Bell's device  /  vayu], [Terminal and session \ Encrypted profile · local Tor proxy]),
    panel([Watson's device  /  vayu], [Terminal and session \ Encrypted profile · local Tor proxy]),
    align(center, sans([↕  Tor connection], color: teal)),
    align(center, sans([↕  Tor connection], color: teal)),
    grid.cell(colspan: 2, panel([Tor onion service  /  Raspberry Pi], [Forward the service's port 7000 to 127.0.0.1 on port 7000.], dark: true)),
    grid.cell(colspan: 2, align(center, sans([↕  Loopback TCP], color: teal))),
    grid.cell(colspan: 2, panel([Relay  /  vayud], [Authenticate mailboxes · route frames · hold ciphertext and signed proofs in memory])))
]
#sub[Which part do I trust?]
I trust each client with its own keys and readable messages. Both clients need the same relay. I rely on it to keep messages available and route them, but the clients check the contents and receipts themselves. I use Tor's onion service to reach the Pi without giving the relay either client's originating IP address. #anchor(25)

Each profile generates its own identifier. The relay uses a public mailbox address for each end of the exchange. It never needs either user's phone number or message keys. #goal("O01") #goal("O02")

#sub[Stopping if Tor fails]
I get the onion address through a channel I trust. The client checks the length, key, version and checksum. A checksum catches typing errors. It cannot tell me whether I chose the right operator. #anchor(26)

The client sends the complete hostname to Tor's local SOCKS5 proxy, so Vayu does not need to look up the hostname itself. It reads exactly the proxy reply so it does not consume the start of the relay's login challenge. If the proxy fails, the remote connection stops. #anchor(27)

#note[#goal("O11") · #goal("O12")  /  I save the route after a successful login. I use a separate profile and an explicit local port for testing. A remote profile refuses to switch to the test relay.]
#pagebreak()

#section[What survives a restart]
#intro[I need to keep enough information to reopen a chat and retry a message. I don't need to keep a readable copy of everything that appeared on screen.]

#fig([The application tables in profile version 5. A contact can own at most one conversation. Each conversation can have many pending and received entries. OpenMLS manages its own tables separately.])[
  #grid(columns: (1fr, 1fr), gutter: 8pt,
    panel([profile  ·  one row], [Singleton, identifier, public key, relay, selected group and contact name]),
    panel([mailbox  ·  one row], [Singleton → profile.singleton \ Local mailbox key pair]),
    grid.cell(colspan: 2, align(left, sans([#h(14pt) contact\_name  ↓  contacts.name], color: teal))),
    panel([contacts], [Primary key: name \ Public key, verification flag, mailbox]),
    panel([conversations], [Primary key: name → contacts.name \ Unique group identifier], dark: true),
    grid.cell(colspan: 2, align(center, sans([Both delivery tables refer to conversations.name through chat  ↑], color: teal))),
    panel([outbox], [Primary key: number \ Unique ID, recipient, ciphertext, chat, time]),
    panel([received], [Primary key: message ID \ Chat and creation time]))
]
#sub[Opening a profile]
Vayu checks for SQLCipher, applies the passphrase and tries to read the schema. A wrong passphrase or damaged mailbox key stops the profile opening. I use the same SQLite connection for OpenMLS and my tables so that changes to both commit or roll back together. #anchor(28)

#sub[Why switching chats changed the schema]
When I only had one chat, changing the group cleared its pending deliveries. With two chats that would throw away a message for Watson just because I selected Holmes. The upgrade copies the old group into conversations, assigns its deliveries to that chat and replaces the old trigger. Deleting a conversation now clears only its own rows.

#block(inset: 9pt, width: 100%, fill: light)[
  ```sql
  SELECT number, ciphertext FROM outbox
  WHERE recipient = ?1 AND chat = ?2 ORDER BY number
  ```
]
I bind the verified address and name to the parameters. The number preserves send order.

#note[#goal("O13")  /  SQLCipher encrypts the profile at rest. I upgrade versions 1–4 in one transaction. Encryption cannot prevent somebody restoring an older copy of the file.]
#pagebreak()

#section[Proving mailbox ownership]
#intro[Watson's address has to stay the same after he reconnects. Anyone with his invitation can see it, so knowing the address cannot be enough to collect his messages.]

#let exchange(detail, to-client: true) = block(width: 100%, inset: (top: 5pt, bottom: 8pt), stroke: (left: .8pt + thin, right: .8pt + thin))[
  #sans(detail, size: 9.6pt)
  #v(4pt)
  #block(width: 100%, height: 6pt)[
    #let colour = if to-client {teal} else {ink}
    #place(left + horizon, line(length: 100%, stroke: .9pt + colour))
    #if to-client {
      place(left + horizon, polygon((0pt, 3pt), (7pt, 0pt), (7pt, 6pt), fill: colour))
    } else {
      place(right + horizon, polygon((0pt, 0pt), (7pt, 3pt), (0pt, 6pt), fill: colour))
    }
  ]
]
#fig([Login for a new connection. Replaying an old answer against a fresh challenge fails.])[
  #grid(columns: (34mm, 1fr, 34mm),
    block(width: 100%, inset: 6pt, fill: light, sans([*Watson's client*])), [],
    block(width: 100%, inset: 6pt, fill: light, sans([*Relay*])))
  #pad(x: 17mm)[
    #set block(spacing: 0pt)
    #exchange[Fresh 32-byte challenge]
    #exchange([Mailbox public key and 64-byte Ed25519 signature], to-client: false)
    #exchange[Registration accepted if the proof is valid and the mailbox is free]
    #exchange[Waiting messages in order, subject to expiry]
  ]
]
#sub[Keeping the original connection]
The client signs a login label, the mailbox address and the challenge together. The relay checks the signature using the address as the public key. A second successful proof must not displace an active owner. I check and register the mailbox under the same lock so two simultaneous logins cannot both claim it. #goal("O10")

#sub[Reading one frame from a stream]
TCP can split one message across reads or return parts of several together. I prefix each frame with the number of bytes that follow, in big-endian order.

#matrix("Relay frame layout", (1.1fr, .75fr, 2.5fr), ("Field", "Bytes", "Validation in protocol version 6"),
  [Length], [4], [Reject a value below 2 or above 65,570.],
  [Version and type], [1 + 1], [Require version 6 and a recognised type.],
  [Destination], [32], [Present only for a Welcome or encrypted message.],
  [Payload], [Variable], [A message carries 1–65,536 bytes. A receipt carries 96, a confirmation 160 and a status reply none.])

#note[The receiver checks the length for that frame type before allocating the payload. A truncated frame is invalid. A close before the next frame starts is a connection loss.]
#pagebreak()

#section[Starting a verified conversation]
#intro[The relay can establish that someone controls a mailbox. Bell still needs to know whether that mailbox belongs to the Watson he meant to contact.]

I use Messaging Layer Security (MLS) through OpenMLS. Each conversation is a group with two members. The library provides the protocol for joining and protecting messages. Vayu decides which contacts to trust and which group belongs to each chat. #anchor(29)

#fig([Two different exchanges. Bell and Watson compare fingerprints independently of the relay. The relay carries the Welcome only when Watson is online.])[
  #grid(columns: (1fr, 38mm, 1fr), row-gutter: 8pt, align: horizon,
    panel([Bell], [Create an invitation]), align(center, sans([Exchange ↔], color: teal)), panel([Watson], [Create an invitation]),
    panel([Verify Watson], [Compare the signing key fingerprint]), align(center, sans([Trusted channel ↔], color: teal)), panel([Verify Bell], [Compare the signing key fingerprint]),
    panel([Create a group], [Add Watson's verified key package]), align(center, sans([Welcome → \ via relay], color: teal)), panel([Check the group], [Accept only a matching sender and membership]))
]
#sub[What an invitation binds together]
The `vayu2:` invitation contains a 16-byte identifier, a 32-byte signing public key and an MLS key package encoded together using URL-safe Base64. I include the separate mailbox address in a signed extension of that package. The client validates the package and checks the two copied fields against it.

Each user compares a SHA-256 fingerprint of the signing key through a channel they trust. If both the invitation and the supposed fingerprint came from an impostor, they could agree. This is why the second channel matters. #goal("O04")

Bell uses Watson's verified package to create a group. OpenMLS produces a Welcome containing the information Watson needs to join. If the relay reports Watson offline, Bell rolls back setup. Only ordinary messages can wait in the queue.

#sub[If a key changes]
A mismatch marks the saved contact as needing verification. Closing the prompt leaves the old key and the warning in place. Reconfirming the original key lets me continue. Verifying a replacement retires that contact's old group and pending deliveries before I start a new conversation. #goal("O05")

#note[Watson's client stages the Welcome before accepting it. It checks the cipher suite, the two members, its own key and the verified inviting key. A failed check rolls back changes to the single-use key package.]
#pagebreak()

#section[Keeping messages in order]
#intro[If Bell sends a new message just as Watson reconnects, I want Watson to see the messages he missed before the one Bell has just written.]

#sub[One queue, several mailboxes]
I keep the encrypted messages in a double-ended queue. Every item gets the same lifetime, so the first one I add will also be the first to expire. I record the acceptance time while holding the lock that protects the queue. That keeps the order of the timestamps consistent even when two clients send at once.

I use a hash map to find a connected mailbox and its current route. The queue has a different job. Looking for one mailbox means scanning the entries, but the scan is bounded and it preserves their arrival order. I can remove expired items from the front without sorting the rest.

#fig([Queue admission after a search for a saved confirmation finds none. A retry cannot extend the lifetime of a waiting copy.])[
  #align(left, block(fill: light, inset: 12pt, width: 100%)[
    #set par(leading: 4pt)
    #raw("remove expired items from the front and subtract their sizes
if destination and message ID already exist
    accept only if the sender also matches
    return without adding another copy
if the mailbox, message or byte limit would be exceeded
    refuse this submission and leave the connection open
otherwise
    append the encrypted message with its acceptance time
    add its size to the running byte count", block: true)
  ])
]
#sub[Where I put the limits]
I allow 64 messages per destination, including live deliveries awaiting a receipt. At 64 KiB each, one mailbox could account for 4 MiB. I stop at 1,024 messages or 16 MiB of payload across the relay, whichever limit I reach first. These limits still allow somebody who knows Watson's address to fill his allowance.

#sub[Preventing a new arrival overtaking the queue]
Each connection has a worker and a lock for writing to its socket. I reserve Watson's writer before making his route visible. Under the shared registry lock I register the route and select his waiting messages. I then release the registry, send the login confirmation and drain the selection. A new send to Watson must wait for his writer. Other clients can still use the registry.

#note[#goal("O06") · #goal("O07")  /  I recheck each expiry before writing. The relay also clears expired entries while idle. A selected message can become too old while it waits for another write.]
#pagebreak()

#section[Retries and signed receipts]
#intro[Watson may have received the text even when Bell is still waiting for a reply. I keep the original encrypted bytes so that a retry has the same identifier.]

#fig([Bell's view of one outgoing message. Only a verified proof for the intended mailbox and message can move it to Confirmed. A timeout can leave the real outcome unknown.])[
  #grid(columns: (1fr, 1fr, 1fr), gutter: 7pt,
    grid.cell(colspan: 3, panel([Saved in Bell's outbox], [Commit the encrypted message and updated MLS state together.], dark: true)),
    ..("No answer", "Watson offline", "Forwarded").map(t => sans([↓ #t], color: teal)),
    panel([Unconfirmed], [Keep the copy and retry the same bytes.], height: 24mm),
    panel([Queued], [The relay holds the copy for Watson.], height: 24mm),
    panel([Awaiting receipt], [The relay wrote to Watson's connection.], height: 24mm),
    grid.cell(colspan: 3, sans([↓  Valid signed proof reaches Bell], color: teal)),
    grid.cell(colspan: 3, panel([Confirmed], [Remove the matching outbox row and update the message on screen.])))
]
#sub[What Watson signs]
Both the relay and Watson calculate a 32-byte SHA-256 digest of the ciphertext. Watson's client looks up the group, checks the contact is still trusted and tries to insert that digest into its received table. The new entry and the changes OpenMLS makes during decryption must commit together. Tampering causes authentication to fail, so the insert rolls back and the client returns neither text nor receipt. #goal("O03")

Only then can the client send a receipt. It signs a receipt label, Watson's address, the login challenge and the digest. The relay checks the signature and removes the matching copy. It passes the receipt, address and challenge to Bell so his client can verify the signature independently.

#sub[Where a reply can go missing]
*Between Watson and the relay.* If Watson receives the same bytes again, the saved digest lets his client issue another receipt without displaying the text again. Deliberately sending the same words creates a new encrypted message.

*Between the relay and Bell.* The relay retains up to 1,024 proofs for up to 14 days. A retry matching both addresses and the digest can recover the proof while Watson is offline. If that record is gone, delivery can be attempted again.

#note[#goal("O08") · #goal("O09")  /  A definite refusal of a new submission removes it from Bell's outbox. A lost reply leaves it there. Clients expire local entries 14 days after creation. The relay counts from acceptance.]
#pagebreak()

#section[Keeping the right chat open]
#intro[I found adding a contact awkward myself. I had to remember which details to exchange, what to check and who should start the chat. With two chats open I also needed to see who would get my next message.]

#figure(image("../figures/draft.svg", width: 100%, alt: "A 110 by 28 terminal. Watson has one unread message. Holmes remains selected and the draft Green folder is addressed to Holmes."),
  caption: [Bell's terminal during a local three-client test. Watson's reply has arrived while Bell is typing “Green folder” to Holmes. The unread count changes, but the recipient above the draft stays the same.])

#sub[Separating a reply from the draft]
With the original line prompt I had to look back through the terminal to see who I had selected. I now keep the editor and cursor with each chat. Switching contacts puts the current chat into a map indexed by name and restores the selected chat's draft, scroll position and unread count. The terminal holds up to 160 entries per chat for that session.

#sub[Two different ways to choose a conversation]
A separate reader passes incoming messages to the session that owns the unlocked profile. I use the group identifier to locate a possible conversation and OpenMLS to authenticate new messages. An incoming message can update a background chat without selecting it. A receipt updates the entry with the matching outbox number.

For an outgoing message I check the selected contact against the saved conversation and mailbox before encrypting. I can press `Ctrl+L`, filter the list and select a name, or click the contact. An incoming reply cannot change that selection.

#note[#goal("O14")  /  Ratatui draws the screen and Crossterm supplies input events. The captured terminal cells show the design in use. The draft and transcript are temporary. Pending encrypted messages survive reopening.]
