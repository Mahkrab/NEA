#import "../template.typ": *

#let arrow(body) = align(center + horizon, sans(body, color: teal, weight: "bold", size: 10pt))
#let row(title, detail) = block(width: 100%, inset: 8pt, fill: light)[
  #set par(leading: 4pt)
  #sans(title, weight: "bold") #h(4pt) #sans(detail, color: grey)
]
#let branch(question, left, right, a, b) = grid(
  columns: (1fr, 1fr), column-gutter: 9pt, row-gutter: 6pt,
  grid.cell(colspan: 2, block(width: 100%, fill: ink, inset: 9pt,
    align(center, sans(question, color: white, weight: "bold", size: 11pt)))),
  arrow([↓  #left]), arrow([↓  #right]), a, b)
#let route(a, b, c) = grid(columns: (1fr, 9mm, 1fr, 9mm, 1fr), align: horizon,
  a, arrow[→], b, arrow[→], c)

#let transfer(body, leftwards: false) = block(width: 100%, inset: (x: 4pt))[
  #arrow(body)
  #v(4pt)
  #block(width: 100%, height: 6pt)[
    #place(left + horizon, line(length: 100%, stroke: .9pt + teal))
    #if leftwards {
      place(left + horizon, polygon((0pt, 3pt), (7pt, 0pt), (7pt, 6pt), fill: teal))
    } else {
      place(right + horizon, polygon((0pt, 0pt), (7pt, 3pt), (0pt, 6pt), fill: teal))
    }
  ]
]

#pagebreak()
#section[Contacting a newsroom]
#intro[Bell can approach a newspaper before he knows anyone who works there. The difficulty comes when he's only willing to discuss the figures with Watson.]

#sub[SecureDrop]
Bell can visit the newspaper's onion service in Tor Browser and leave a message. A secret codename lets him come back to check for replies. In the traditional two-computer workflow, a journalist downloads the encrypted submission on one machine and carries it to a second, offline machine to read it. #anchor(8) #anchor(9)

#fig([Where the readable text occurs in a SecureDrop submission when Bell hasn't encrypted it himself. The private key stays on the Secure Viewing Station. #anchor(10) #anchor(9)])[
  #route(panel([Tor Browser], [Bell types his correction.]),
    panel([Application server], [Readable in memory during encryption.], dark: true),
    panel([Server disc], [File encrypted with the newsroom's OpenPGP public key.]))
  #v(6pt)
  #arrow[↓  Journalist downloads the encrypted file and transfers it on removable media]
  #v(6pt)
  #row([Secure Viewing Station], [The journalist decrypts the file here, away from the network.])
]

Somebody who obtains a copy of the stored file would still need the key. Somebody with access to the server's memory as the submission arrives might see the original. I want Bell to be able to send his correction even if he wouldn't trust the person running the relay with the figures.

#sub[GlobaLeaks]
GlobaLeaks gives Bell a receipt to return to his report. The status *Opened* means at least one recipient has opened it, which would be useful if any journalist on duty could stop publication. Watson could still be asleep. #anchor(11)

In the hybrid format described in version 5.0.101, GlobaLeaks encrypts the answers and comments with a random content key using AES-256-GCM. Each reader gets a separately protected copy of the content key and the report's private key. That allows several people to read one encrypted report without sharing a password. Optional key escrow lets an administrator help recover access, which also places considerable trust in whoever holds the escrow keys. #anchor(12)

For Bell, the important decision comes before he submits anything. If only Watson should be able to read it, Bell needs to establish whose key he's using before the text leaves his laptop.

#pagebreak()
#section[Verifying a contact]
#intro[Bell can give any contact the name “Watson”. The name only becomes useful once he's established whose messages will appear beside it.]

#sub[Checking an invitation]
Briar lets two people add each other by scanning a QR code on each other's phones. They can also exchange links if they can't meet. #anchor(13) If Bell knows Watson by sight, there's an advantage to meeting him. He can see whose phone he's scanning.

Suppose Bell receives an invitation by email instead. He replies asking Watson to confirm it. If somebody else has access to Watson's email account, they could have sent the invitation and answered Bell's question.

Signal gives each pair of contacts a *safety number* which they can compare in person or over another channel. #anchor(14) If Watson reads the number to Bell when they meet, Bell can compare it with the one on his own phone. If Watson emails it to him, Bell is back to relying on whoever controls the email account.

For an individual key, Bell could compare a *fingerprint*, a digest calculated from the public key, with the one Watson gives him independently. He could then keep a record of the key he'd checked against Watson's name.

#matrix("Deciding whether to trust the contact", (1fr, 1.3fr), ("Evidence available to Bell", "What I'd allow Bell to do"),
  [A new invitation with no independent check], [Keep the contact details pending. Sending the correction now would mean trusting the delivery channel.],
  [A fingerprint matching the one Watson supplied in person], [Start a conversation with the verified contact and recognise the same key on a later visit.],
  [A new key for a name Bell already recognises], [Pause sending and check the replacement independently, even if the new invitation is correctly signed.])

#sub[Yesterday's message]
Replacing a phone or reinstalling Signal can change the safety number. Once Bell has marked a number as verified, he has to approve a change before he can send again. Signal also says it won't resend an undelivered message after the number changes. #anchor(14)

I think the awkward part for Bell is that the warning looks the same whether Watson has replaced a broken phone or somebody else is trying to pass themselves off as Watson. Even if Bell checks the replacement key today, he addressed yesterday's correction to the old one. I'd want an automatic retry to stop as soon as a change comes to light, leaving Bell to decide whether to send the information to the new device.

#pagebreak()
#section[Signal and the first message]
#intro[Watson's phone can do part of the work before Bell even knows he wants to contact him. That's how Bell can send an encrypted first message whilst Watson is offline.]

#sub[What Watson leaves behind]
Signal's Post-Quantum Extended Diffie–Hellman protocol (PQXDH) uses *prekeys*. Watson's device generates keys in advance and uploads the public parts to Signal. Watson signs some of them with his identity key and keeps the private parts on his device. #anchor(21)

#fig([Bell sends the first message whilst Watson is offline. Watson collects it when he reconnects. #anchor(21) #anchor(19)])[
  #grid(columns: (1fr, 1fr, 1fr), gutter: 6pt,
    panel([Bell], [Sender], dark: true),
    panel([Signal], [Service], dark: true),
    panel([Watson], [Recipient], dark: true))
  #pad(x: 25mm)[
    #grid(columns: (1fr, 1fr), row-gutter: 8pt,
      [], transfer([1   Publish prekeys], leftwards: true),
      transfer([2   Fetch public bundle], leftwards: true), [],
      transfer([3   Send ciphertext]), [],
      [], transfer([4   Collect ciphertext]))
  ]
]
#sub[How both phones arrive at the same key]
Bell's phone checks the signatures in the bundle. PQXDH combines several Diffie–Hellman calculations with a post-quantum key encapsulation mechanism. Encapsulation gives Bell's phone a secret and some data to send with the first message. When Watson reconnects, his phone uses its private key to recover that secret. Both phones can then derive the same starting key. #anchor(21)

The signatures tie the signed prekeys to an identity key. Bell still has to check whose key it is.

#sub[Keys for subsequent messages]
Signal's Double Ratchet derives a different key for each message. Once the device has discarded an old message key, somebody who obtains the current chain key can't work backwards to recover it. This helps give earlier messages *forward secrecy*. #anchor(22)

There is a cost to throwing keys away promptly. If message two arrives before message one, the client needs to keep the skipped key until the missing message turns up or it gives up waiting. Signal also describes a Triple Ratchet which combines the Double Ratchet with a post-quantum ratchet. #anchor(22) #anchor(23)

#pagebreak()
#section[Copies, devices and delivery]
#intro[Suppose Bell and Watson each have two devices. Bell types one correction on his phone, yet WhatsApp has three other devices to keep up to date.]

WhatsApp gives each linked device an identity key. In a private chat the sending device obtains the device lists and establishes a separate encrypted session with each of the other devices. Meta calls this *client fanout*. #anchor(25)

#fig([One send in a private WhatsApp chat. A, B and C represent different encrypted copies of the same text. The arrows show the intended destinations via WhatsApp. #anchor(25)])[
  #grid(columns: (1fr, 42mm, 1.2fr), align: horizon, row-gutter: 7pt,
    grid.cell(rowspan: 3, panel([Bell's phone], [Type once. Encrypt separately for three other devices.], dark: true)),
    transfer[Copy A], panel([Bell's tablet], [Bell's other device]),
    transfer[Copy B], panel([Watson's phone], [First recipient device]),
    transfer[Copy C], panel([Watson's laptop], [Second recipient device]))
]
If Watson only links his laptop tomorrow, Bell's phone couldn't have encrypted a copy for it today. WhatsApp handles this separately. Watson's phone packages up recent history and sends the key for the encrypted bundle through an end-to-end encrypted message. The laptop downloads the bundle and saves the history in its local database. #anchor(25)

#sub[Waiting for the second device]
Signal keeps a separate mailbox for each device. A message can wait there for up to 45 days, although the service removes that device's copy sooner when the device confirms receipt. Session describes a 14-day period from sending for a message on its storage network. Copies can remain on the users' devices. #anchor(19) #anchor(20)

If Bell sends his correction on 1 June and Watson next connects on 22 June, the three weeks are within Signal's stated limit. Session's waiting copy would already have expired. Neither limit tells me how long Watson could read a message he'd collected on 2 June.

#sub[Interpreting the receipt]
Signal distinguishes reaching the service, reaching a device and being read. Both people have to enable read receipts for Bell to see the last of these. #anchor(18) Watson could read the correction on his phone at breakfast whilst a copy was still waiting for his laptop. I'll limit my example to one device each so that there's no doubt which device Bell expects to hear from.

#pagebreak()
#section[Briar and interrupted connections]
#intro[Bell sends two messages. Watson receives the first one, but the connection drops before Bell finds out. When they reconnect, only the second message needs to travel in full.]

#sub[Exchanging message identifiers]
Briar can connect directly over Bluetooth or Wi-Fi, or use Tor over the internet. Briar's Java synchronisation code runs over encrypted streams provided by the Bramble Transport Protocol. #anchor(26) #anchor(27) #anchor(28)

The Bramble Synchronisation Protocol gives each message an identifier. Bell can offer Watson a list of identifiers before sending the messages themselves. Watson's device compares the list against the messages it already holds. #anchor(27)

#fig([One pass through Bramble's offer and request exchange. An acknowledgement tells the other device that a message is held locally. It says nothing about whether Watson has read it. #anchor(27)])[
  #row([Bell offers], [Message identifiers A and B])
  #v(5pt)
  #arrow[↓  For each identifier]
  #v(5pt)
  #branch([Does Watson already have this message?], [Yes · A], [No · B],
    panel([Acknowledge A], [Watson returns the identifier. Bell doesn't need to send A again.]),
    panel([Request B], [Watson asks Bell to send the missing message.]))
  #grid(columns: (1fr, 1fr), gutter: 7pt, [],
    arrow[↓  Bell sends B], [],
    panel([Acknowledge B], [Watson receives B and returns its identifier.]))
]
#sub[Why the order matters]
Bell offered two identifiers but only had to send one complete message. If the acknowledgement of B gets lost, Watson can acknowledge B directly the next time Bell offers it.

That exchange relies on a reply. Briar also supports carrying messages on removable storage. Waiting for a request before sending the text could mean another trip with the memory stick. On a one-way transfer Bramble skips the offer and sends the outstanding messages. #anchor(27)

If the two people miss each other altogether, Briar Mailbox can collect encrypted messages on a spare Android phone left connected to power and Wi-Fi. #anchor(29) I can't assume Watson has a second phone to leave running, so I need to account for the waiting copy elsewhere.

#pagebreak()
#section[Session and distributed storage]
#intro[Session lets Bell set up an account without a phone number or email address. Watson gives him an Account ID, a public key which also determines where to leave a message. #anchor(30) #anchor(31)]

A group of computers called a *swarm* stores copies for Watson. If one goes offline, he can collect from another. Session Desktop uses libsodium for Ed25519 and X25519 operations. Its local SQLite database, encrypted with SQLCipher, holds identity keys as well as records of pending and processed messages. #anchor(31) #anchor(32)

#fig([A private text message travelling between two Session Desktop clients. The three intermediate nodes carry a request to the destination. The swarm holds the waiting copy. #anchor(31) #anchor(32)])[
  #row([Bell's device], [Save the pending message locally, encrypt it and prepare the request.])
  #v(6pt)
  #arrow[↓  Onion request]
  #v(6pt)
  #route(panel([First node], [Sees Bell's connection]),
    panel([Middle node], [Passes the request on]),
    panel([Exit node], [Contacts the destination]))
  #v(6pt)
  #arrow[↓  Encrypted message]
  #v(6pt)
  #panel([Watson's swarm], [Several nodes store messages for the same Account ID.], dark: true)
  #v(6pt)
  #arrow[↑  Watson polls through an onion path     ↓  Waiting messages]
  #v(6pt)
  #row([Watson's device], [Check the signature, decrypt the message and update the local database.])
]
#sub[The state a client needs to keep]
Session describes its one-to-one encryption protocol as *stateless*. The two devices can handle a message without keeping a shared sequence of earlier encryption keys. The protocol documentation lists the reintroduction of forward secrecy amongst the aims of a subsequent version. #anchor(33)

The desktop application still has quite a lot to remember. It saves pending messages locally so it can resume after a restart, increasing the delay between failed attempts. When Watson polls for new messages it remembers the last hash fetched for each node, account key and category of data. If that message has been deleted, the node may return older messages again. #anchor(32)

A second set of hashes records messages already processed. #anchor(32) Knowing where to resume a download from one node tells Watson very little about what his device has collected from another. Even with one relay I'd have the same difficulty if Watson disconnected just before acknowledging a delivery.

#pagebreak()
#section[Metadata and network privacy]
#intro[The newspaper publishes Watson's article on Friday. Somebody suspects Bell was his source and wants to establish whether the two were in contact on Thursday.]

#sub[Recognising the same person]
Signal requires a phone number at registration, although Bell can give Watson a username and keep his number private. Suppose Watson interviewed Bell last year and they spoke on Signal using Bell's phone number. If Watson starts a chat using the username and Bell accepts, Signal merges the conversations. Watson can now associate the username with the number he already had. #anchor(15) #anchor(16)

Bell could make much the same mistake with Session by putting his Account ID on his personal website. A service can dispense with personal registration details and still recognise the same account each time it connects.

#sub[Connecting to the relay]
A direct connection gives the server the client's public IP address. Session passes requests through several nodes so that the first sees where the request came from and a different node contacts the destination. #anchor(32) Tor offers another way to reach a service without giving it the client's address.

#fig([A simplified Tor onion service connection. Each side builds its own circuit to the rendezvous point. The service can still see the information sent to it by the application. #anchor(34)])[
  #grid(columns: (1fr, auto, 1fr, auto, 1fr), gutter: 5pt, align: horizon,
    panel([Bell], [Connects through Tor on his computer.]),
    arrow[→], panel([Rendezvous], [Joins the two circuits and relays encrypted traffic.], dark: true),
    arrow[←], panel([Onion service], [Reaches the same point through Tor.]))
]

If Tor stops working, even one direct retry would give Bell's address away. I'd much rather have to wait for the connection to come back.

#sub[Records of a conversation]
In one published response to a subpoena, Signal supplied the date and time an account was created and the date it last connected. It didn't have the time of that last connection. #anchor(17) Even if I had the same information for Bell and Watson, I couldn't tell whether they were online together. A relay handling both mailbox addresses on Thursday could associate them immediately, even if neither address contained a name.

#pagebreak()
#section[Keys for a private conversation]
#intro[Signal can start a conversation with somebody who's asleep. For Bell and Watson I can allow one overlap to exchange contact details, provided they won't need to repeat it every time they speak.]

#sub[An alternative to Signal's prekeys]
Signal's `libsignal` provides Java, Swift and TypeScript interfaces to its Rust code. Its maintainers say they don't support use outside Signal. #anchor(24) I looked at Messaging Layer Security (MLS) because there's a published standard and a Rust library, OpenMLS, with documentation for establishing and reopening conversations. A group can have as few as two members. #anchor(35) #anchor(36) #anchor(37)

#fig([Establishing a two-member MLS group. I've left out the delivery service so the arrows show which participant supplies each piece of information. #anchor(35) #anchor(36)])[
  #grid(columns: (1fr, 1fr), gutter: 8pt,
    panel([Watson], [Keeps the private keys for his key package.], dark: true),
    panel([Bell], [Checks the package and the identity of the signer.], dark: true))
  #pad(x: 25mm)[
    #transfer[1   Signed KeyPackage]
    #v(6pt)
    #transfer([2   Encrypted group secrets in a Welcome], leftwards: true)
  ]
  #grid(columns: (1fr, 1fr), gutter: 8pt,
    panel([Watson joins], [Uses his private key to recover the group secrets.]),
    panel([Bell adds Watson], [Creates a new group state which includes Watson.]))
]

A normal key package is intended for a single use. An online directory could supply one when Watson was away, but it would have to keep track of which packages had been taken and Watson would need to replenish them. #anchor(36) Agreeing to meet online once lets the pair exchange invitations themselves. It's a restriction on whom Bell can reach, even though MLS itself allows asynchronous setup.

#sub[Reopening a conversation]
In the OpenMLS example, `create_message` takes the text as bytes and returns an `MlsMessageOut` for transmission. I was particularly interested in what happens to the key. OpenMLS discards the encryption key immediately, so even Bell can't use the group to decrypt his own outgoing copy afterwards. #anchor(41)

Bell can still retry by sending the saved ciphertext unchanged. To read Watson's reply, however, he'll need the current state of the conversation. OpenMLS can reload a group by its identifier from a storage provider, which must protect the group's keys. #anchor(37) Keeping that state and keeping a readable transcript are separate decisions.

#pagebreak()
#section[Authentication and proof of receipt]
#intro[Removing “Don't” from Bell's correction would reverse his instructions. Even if nobody can alter the text, a false acknowledgement could persuade the relay to remove it before Watson has had a chance to collect it.]

#sub[Protecting the text]
One of the cipher suites in the MLS standard combines X25519 for key agreement within its key encapsulation mechanism, SHA-256 for hashing, AES-128-GCM for authenticated encryption and Ed25519 for signatures. #anchor(35) Anyone with the public key can check an Ed25519 signature, whereas checking an AES-GCM tag requires a shared secret.

AES-GCM produces an authentication tag alongside the ciphertext. To check it Watson's device needs the key, a value unique to that encryption under that key (the *nonce*) and the same associated data, such as authenticated header fields. If the tag doesn't match, the device must reject the message without releasing any text. #anchor(38) A rejected copy must leave Watson able to receive the genuine correction later.

#sub[Collecting somebody else's mail]
Bell has to know Watson's mailbox address to send him anything, so knowing the address can't entitle him to collect Watson's mail. I found a useful comparison in Secure Shell (SSH). A client can sign a login request which includes the session identifier. The server checks the signature against an authorised public key. A recorded answer belongs to that particular session. OpenSSH supports Ed25519 for this purpose. #anchor(39) #anchor(40)

#fig([The difference between proving ownership of a mailbox and acknowledging one item in it. These are the checks I need even if Watson collects several messages at once.])[
  #grid(columns: (1fr, 1fr), gutter: 7pt,
    panel([At login], [Evidence tied to this connection and Watson's mailbox.], dark: true),
    panel([After processing A], [Evidence tied to Watson's mailbox and this particular message.], dark: true),
    arrow[↓], arrow[↓],
    panel([Relay], [May release the waiting copies to Watson.]),
    panel([Relay and Bell], [Can identify A as received. B still needs its own receipt.]))
]

There has to be a link between the mailbox key and the identity Bell checked in the first place. Otherwise Bell could verify a perfectly genuine signature from the wrong mailbox. A signed invitation containing the mailbox address would give him something to check against Watson's verified key.

I'm relying on Watson's device to acknowledge the correction only once it has accepted it. Even a genuine receipt gives Bell no assurance that Watson has changed the article.
