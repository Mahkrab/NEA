#import "../template.typ": *
#chapter[Analysis]
#section[Problem description]
#intro[I am building Vayu as an encrypted, delay-tolerant messenger. I want two people to be able to exchange private messages without giving the service their names, phone numbers or email addresses, even when they connect at different times.]

#sub[Intended users]
I originally had journalists, whistleblowers and “spies” in mind. I'll concentrate on the example of a journalist and a confidential source, where even the fact that the two are in contact could be sensitive, regardless of what the message says. Along with the aspect of security in both connections and messages, suppose the source does not have extended periods of time to contact the jounalist, or they are situated in different timezones, the source needs to be able to send a message, and be able to leave the device, and potentially remove/encrypt the record of the conversation.  

Throughout this project I will use "Bell", and "Watson", as the two primary examples of users of Vayu, this comes from the first telephone conversation, between Alexander Graham Bell and Thomas A. Watson in 1876. 


#sub[Communication and delivery]
If both people had to be online together, the source in my example may never be able to get a message through, endangering the sources ability to push information to the recipient. This presents the problem of delayed delivery, which has been an ongoing topic in the engineering world, particularly in messaging services, and more interestingly, NASA, where *spaceships*, continually lose contact with the base. Something has to hold a copy in the meantime. This is where the *relay* comes in to play, this will be a server between the user and the recipient, which will hold the message for a time, until the recipient is able to receive it, whilst still not knowing the contents, or identities of the involved participants. 

There is another difficulty, Bell sends "Urgent message, help...", and immediately loses his connection, due to his circumstances and connection. Perhaps the message never left his laptop, or perhaps it did, and he is needlesly worried. Bell could be looking at the exact same error in either case. 

I need to give Bell a way to try again without making Watson think he has been asked twice. Equally, Bell might get fed up waiting and deliberately ask the same question again. Comparing the words would make those two cases indistinguishable. 

With the complexity of encrypted delivery across networks, the ability to debug problems, and have in depth errors relating to the problem will be extremely important, both for deveopment, and the user. 

#note[*Delay tolerance*  /  I am allowing a gap between one person sending and the other collecting. Each person still needs a connection to the relay at some point.]
#pagebreak()

#section[Historical background]

#sub[Agreeing how to read a message]

The need to protect a message has been a staple of human communication for centuries, the issues of privacy and security have existed long before the concept of computers, and the internet, and have only become moirecomplex and prevelent with the rise of digital communicationn. 

The ideas of the "right to privacy", and the continued development of encryption and secure communication methods have been a constant struggle between those who wish to protect their communications, and those who witsh to intercept.

The earliest known use of encryption was in the 600BC. It worked by reversing the alphabet, so the first letter swaps with the last, the second with the second to last, and so on. In Hebrew, this pairs Aleph (A), and Beth (B), with Shin (Sh), giving the cipher its name "Atbash". Historically it is most famous for its use in the biblical book of jeremiah, where it was used to disguise the names of Babylonian kings. 

100 years later, the famous Caesar cipher, which is a simple letter substitution cipher, was used by Julius Caesar to protect his private letters. 

By the Second World War, the Enigma machine was used by the Germans to encrypt their communications. The machine used a series of rotors to create a complex substitution cipher, which at the time was thought to be unbreakable. in 1940, Alan Turing and his team at Bletchley Park were able to rbeak the enigma code, by using a guessed piece of the original message, known as a *crib*, to rule out impossible rotor settings. 
In 1977, Ron Rivest, Adi Shamir and Leonard Adleman described the system known as RSA. It allowed someone to publish an encryption key, while keeping the corresponding decryption key private. This addressed the difficulty of giving a sender a way to encrypt a message without first sharing a secret key through a secure channel. 

Phil Zimmermann brought these ideas to personal email with the release of Pretty Good Privacy (PGP) in 1991. In [*Why I Wrote PGP*](https://www.philzimmermann.com/EN/essays/WhyIWrotePGP.html), he argued for ordinary people's ability to protect private conversations, including communication with political dissidents. His comparison between an encrypted email and a letter inside an envolope makes the purpous clear: wanting privacy does not make a conversation suspicious. 

For Vayu, this history connects the mathematics of encryption with the practical problem of communicating privately. I want to use established cryptography, while also addressing contact verification, delivery and usablity.

#pagebreak()

#section[Investigation]

#sub[How I researched the problem]
I used the developers documentation of multiple applications, to follow what a source would have to do to contact a journalist, leave a message and come back for a reply. I was particularly interested in the points at which the user had to trust somebody else with information, as this was the main importance of Vayu.

These comparisons describe the published behaviour of the services. I have used the developers' explanations and support material, rather than independently assessing their security. The journalist and source are an example of intended use, and their needs remain assumptions until I can discuss them with potential users.

#sub[Pre-existing software]
The table compares the services by purpose, encryption, availability and registration requirements. The listed languages describe parts of their implementations and are not necessarily exhaustive. The issues column records where each service differs from the scope I want for Vayu.
#pagebreak()
#set page(flipped: true)
#sub[Comparison of existing software]
#block[
#set text(size: 9.3pt)
#set par(leading: 3.6pt)
#counter("tables").step()
#context [#label([Table #counter("tables").display()]) #h(4pt) #sans([Existing software and its relevance to Vayu], weight: "bold")]
#v(7pt)
#table(
  columns: (20mm, 34mm, 23mm, 28mm, 30mm, 27mm, 15mm, 15mm, 1fr),
  inset: (x: 4pt, y: 7pt), stroke: (x: none, y: .5pt + thin),
  fill: (_, y) => if y == 0 {light},
  table.header(..("Service", "Description", "Source and licence", "Encryption", "Platforms", "Languages", "Phone", "Email", "Issues for Vayu").map(h => sans(h, weight: "bold", size: 8.5pt))),
  [*Signal* \ #anchor(9) #anchor(10)], [Private messenger with messages and calls.], [Open source. Signal Desktop uses AGPL-3.0.], [End-to-end by default.], [Android, iOS, Windows, macOS, Linux.], [Java, Kotlin, Swift, TypeScript, C++.], [Yes], [No], [Requires a phone number at registration.],
  [*Briar* \ #anchor(13) #anchor(14)], [Private messenger designed for resilient communication.], [Open source.], [End-to-end encrypted.], [Android.], [Java.], [No], [No], [Direct synchronisation needs an opportunity to connect. Optional Mailbox supports offline collection.],
  [*Session* \ #anchor(15) #anchor(16)], [Messenger using account IDs and decentralised storage.], [Open source.], [End-to-end encrypted.], [Android, iOS, Windows, macOS, Linux.], [C++, Kotlin, Swift, TypeScript.], [No], [No], [Uses a distributed network and protocol with a different operational scope.],
  [*SecureDrop* \ #anchor(17) #anchor(18)], [Whistleblowing submissions and replies for newsrooms.], [Open source, AGPL-3.0.], [Submissions encrypted in transit and at rest.], [Web. Hosted by news organisations.], [Python.], [No], [No], [Designed for contacting a newsroom rather than a general conversation.],
  [*GlobaLeaks* \ #anchor(19)], [Organisation-run reporting platform.], [Open source, AGPL-3.0 with additional terms.], [Encrypted submissions and protected access.], [Web. Self-hosted.], [Python.], [No], [No], [Organises reports as cases rather than ongoing private chats.],
  [*WhatsApp* \ #anchor(11) #anchor(12)], [General-purpose messaging and calls.], [Proprietary.], [Personal messages end-to-end encrypted by default.], [Android, iOS, Windows, macOS, Web.], [C++, Java, Kotlin, Swift, TypeScript.], [Yes], [No], [Requires a phone number and relies on a central service.],
)
#v(8pt)
]
#pagebreak()
#set page(flipped: false)

#section[Approaching an organisation]
#intro[A source may want to approach a newsroom without already knowing an individual journalist. SecureDrop and GlobaLeaks show how a reporting system can support that first contact.]

#sub[SecureDrop]
SecureDrop is operated by a news organisation. A source submits material through its service and receives a codename, which they can use to return and check for a journalist's reply. The codename therefore needs to be kept safe. Losing it can prevent the source from returning to the same exchange. #anchor(17) #anchor(18)

This workflow is useful when the source knows which organisation to approach but has no established contact there. Vayu addresses a different part of the problem. Bell needs to exchange contact details with Watson and verify the key before relying on their conversation. That creates an initial contact problem which Vayu does not solve on its own.

SecureDrop also makes the point at which encryption happens important. Its documentation explains that a submission can be present in readable form in server memory before it is encrypted, unless the source has encrypted it first. For Vayu I want the sender's client to encrypt the message before the relay receives it. #anchor(17)

#sub[GlobaLeaks]
GlobaLeaks supports an organisation's reporting process. A person submitting a report receives an access code to follow the report and read responses. Like SecureDrop's codename, the code helps the person return without making their real name the basis of access. #anchor(19)

A report and an ongoing conversation have different purposes. An organisation may need to manage reports as cases. In my example Bell instead needs to recognise Watson across messages and know that each reply goes to the intended contact. I have therefore focused Vayu on one-to-one conversations, with separate verification of the contact's key.

#sub[What this comparison cannot establish]
The services' documentation explains their intended workflows and security measures. It does not tell me whether a first-time Vayu user will understand a fingerprint, keep their contact details safe or recognise when a message has been delivered. Those questions need observation and feedback from users.
#pagebreak()

#section[Identity and contact verification]
#intro[There are three different questions here. Where do I send the message? Who controls that address? How do I know it belongs to the person I meant to contact?]

#sub[Signal]
I can give a contact a different name in my address book without changing who receives my messages. In much the same way, keeping a phone number out of sight of another user is a different decision from requiring it to register. My aim for Vayu is to avoid collecting it in the first place. #anchor(9)

Signal gives each one-to-one chat a safety number. Two people can check it together, for example when they meet. If they have marked it as verified and it changes, they have to approve the change before sending again. #anchor(10)

A change might have an innocent explanation. Watson could have replaced his device. My difficulty is that Bell's client can't establish that from the new key alone. If dismissing a warning also accepts the new key, Bell could trust a stranger simply by closing a dialogue box. I want him to check the replacement first.

#sub[Delivery status]
Signal distinguishes a message reaching its service, reaching a recipient's device and being read, subject to the user's receipt settings. It also keeps temporary encrypted queues for offline devices. #anchor(21) #anchor(22)

That distinction is important if Watson is away. Bell can know that a relay accepted a message without knowing whether Watson's device has collected it. A confirmation from the recipient's client is stronger evidence of delivery, but it still cannot establish that Watson has read the text. I need separate states in Vayu and a way to recover when a confirmation goes missing.
#pagebreak()

#sub[Briar]
Briar lets two people scan codes in person or exchange links remotely. The advantage of scanning Watson's screen is that Bell can see who is showing him the code. With a link, Bell also has to consider who supplied it. #anchor(13) #anchor(20)

Briar can synchronise over Bluetooth, Wi-Fi or Tor, which is useful where an internet connection is unavailable. Its direct exchange needs an opportunity for devices to connect. The optional Briar Mailbox can stay online to receive messages for a user whose main device is offline. #anchor(13) #anchor(14)

A relay gives Vayu a place to hold a message without overlapping connections. It also introduces a dependency. If that relay is unavailable, neither user can rely on it to accept or deliver a waiting message. Direct communication would change that trade-off, but is outside the implemented scope.

Suppose somebody substitutes their own invitation for Watson's. If Bell asks for a second copy over the same compromised channel, both copies could agree. I want Bell to compare a *fingerprint*, a short representation of the contact's public key, through a channel he already trusts. The usefulness of that check depends on how he obtains the other copy.

#sub[Session]
Session creates an account ID from a public key without requiring a phone number or email address. Other users can use the ID to make contact. The same ID also gives somebody observing it a way to recognise the account again. #anchor(15)

Session describes groups of network nodes, called swarms, that keep messages for an account. Copies across several nodes can help when an individual node is unavailable. Its documentation also describes onion routing to limit what individual nodes learn about a route. #anchor(15) #anchor(16)

For Vayu, a single relay is a more manageable design, but it has no other node holding a replacement copy if it fails. Protecting the route and spreading storage are separate choices. My use of an onion service does not make Vayu's relay distributed.

Even if Bell's ID tells me nothing about him, a direct connection to my relay would still give it his IP address. I need to consider how he reaches the relay as well as how he registers.

For Vayu I can use a persistent public address to solve the delivery problem. The relay needs evidence that the person collecting a message controls that address. Bell needs his own evidence that it belongs to Watson. Having the relay vouch for both would give it a say in who Bell trusts.
#pagebreak()

#section[Where information is stored]
#intro[If Bell closes Vayu, I want him to be able to reopen the same conversation. If Watson is offline, I want the message to wait for him. These sound similar, but they require different information to be kept in different places.]

#sub[Who keeps the waiting copy?]
#matrix("Storage and availability", (25mm, 1fr, 1fr), ("Service", "Where the data waits", "What that means for delivery"),
  [*Signal* \ #anchor(21) #anchor(22)], [Each linked device has its own temporary queue of encrypted messages while offline.], [A service accepting a message, a device receiving it and a person reading it are three different events.],
  [*Briar* \ #anchor(14) #anchor(23)], [Briar can synchronise over Bluetooth, Wi-Fi or Tor. A user can leave a spare Android device running Briar Mailbox.], [Direct synchronisation needs an opportunity to connect. A Mailbox can take the place of an offline device until it returns.],
  [*Session* \ #anchor(15) #anchor(16)], [Several nodes in a group called a swarm store messages for an account.], [Another copy may remain available when one node goes down. I would also have to account for several copies when removing a message.],
  [*SecureDrop* \ #anchor(17)], [The application server stores encrypted submissions. Unless the source encrypts first, the material can reach server memory in readable form.], [Encrypting a file on disk would be too late for Vayu. Bell's client needs to encrypt the text before sending it.])

#sub[What should remain on my device?]
Briar stores the account on the device and protects it with a password. It also supports transferring encrypted messages on removable media. Carrying a message on a memory stick solves a transport problem. It tells me very little about what the computer kept after I unplugged it. #anchor(23) #anchor(24)

I need to keep my keys, the contacts I have checked and enough information to continue each conversation. I also need an encrypted copy of an outstanding message if I am to retry it after a restart. None of those requirements obliges me to keep a permanent transcript. The cost is that I can't assume I'll be able to look back through yesterday's messages.
#pagebreak()

#section[Findings for Vayu]
#intro[The simplest solution to one part of the problem often makes another part harder. Keeping a copy helps Watson collect his message. Keeping it indefinitely gives the service a record of their correspondence.]

#matrix("How the investigation shaped my requirements", (1fr, 1.17fr, 29mm), ("Finding", "Requirement for Vayu", "Objectives"),
  [Session can address an account without a phone number. An internet connection can still reveal an IP address.], [Require no personal registration details. Hide the originating address from the remote relay and stop if the private route fails.], [#goal("O01") #goal("O11") #goal("O12")],
  [The point at which SecureDrop encrypts a submission affects what the server can see.], [Encrypt before transmission. The recipient must also be able to detect changes made in transit.], [#goal("O02") #goal("O03")],
  [Signal and Briar give contacts ways to check whom they are dealing with. An address can be copied.], [Verify the contact independently. Stop sending after a key change. Require proof before handing over or removing a waiting message.], [#goal("O04") #goal("O05") #goal("O10")],
  [Briar Mailbox and Session provide somewhere for messages to wait.], [Allow collection while the sender is away. Stop retaining the waiting copy after acknowledgement or expiry.], [#goal("O06") #goal("O07")],
  [Signal distinguishes delivery states. A missing reply leaves Bell unsure which state applies.], [Show only what the client can establish. Retrying the same delivery must not repeat the text on Watson's screen.], [#goal("O08") #goal("O09")],
  [Briar can reopen a protected local account.], [Keep keys and conversation state protected between sessions.], [#goal("O13")])

#sub[Using more than one chat]
I found adding a contact awkward myself. I had to remember which details to exchange, what to check and who should start the chat. Once I could talk to Watson and Holmes from the same profile, it also mattered where an unfinished message went when I switched between them.

I added #goal("O14") during development. I want to see the recipient beside the draft and be able to return to that draft even if the other person replies in the meantime.
#pagebreak()

#section[Scope and assumptions]
#intro[My aim is to let a journalist and a source exchange private text messages without revealing their real-world identities to the relay. I use one device per person and a separate one-to-one conversation for each contact.]

#sub[What I mean by private]
*Message privacy.* I assume Bell and Watson trust their own devices and have a way to compare contact details independently. The relay can route encrypted messages, but must have no keys with which to read them. An unlocked device has access to the text. Vayu cannot protect it from somebody who controls that device.

*Anonymity.* Registration should reveal no personal details. In remote use the relay should see neither client's originating IP address. If the private connection fails, trying a direct connection even once would defeat that requirement. I would rather interrupt the conversation.

A persistent address is useful precisely because the relay recognises it again. That also lets it link visits, identify pairs of mailboxes and observe message sizes and times. Somebody who can watch both ends of the network might be able to relate their traffic. I haven't assumed protection against that observer or against a user identifying themselves in a message.

#sub[What I mean by delay-tolerant]
Both people need to be online to start a chat. Once they have done so, either can leave a message for the other. I chose 14 days to allow somebody to be away for up to two weeks. That is my starting limit. I still need to find out how well it suits the intended users.

I have chosen one continuously running relay. It keeps the queue in memory, so stopping it loses every waiting copy. If Bell still has an outstanding message he can retry it when he returns. I cannot promise Watson will receive it while Bell stays offline after a relay restart.

#sub[What I have left outside the project]
Direct peer messaging and several cooperating relays would change where messages wait and who is responsible for removing them. I have kept to one relay and established cryptographic libraries. Running from removable storage and ensuring that a computer keeps no traces are separate problems. My current design saves a protected profile on the device.
#pagebreak()

#section[Modelling the problem]
#intro[The important distinction is between what has actually happened to a message and what each person has enough evidence to say about it.]

#matrix("One message viewed from both ends", (.92fr, 1.2fr, 1.25fr), ("Event", "What Bell knows", "What Watson can do"),
  [Bell gets no reply.], [Acceptance is uncertain. The message or the reply could have been lost.], [Collect the message if it reached the relay, even while Bell is unsure.],
  [The relay confirms queueing.], [The service accepted a copy. Bell can close the client.], [Reconnect and collect it before expiry while the relay stays up.],
  [Watson's client accepts the message.], [Until a receipt arrives, Bell may still be waiting for confirmation.], [Read the text. His client can acknowledge the same delivery again if its receipt goes missing.],
  [Bell verifies the receipt.], [Watson's client processed this message. Bell cannot tell if Watson read it.], [Read or reply in his own time. The relay no longer needs the queued copy.],
  [A waiting copy expires.], [Without a receipt Bell has no proof of delivery. Expiry alone cannot settle what Watson saw.], [That copy is no longer available for collection.])

#sub[Information needed by each participant]
#matrix("Information that has to survive a gap in communication", (32mm, 1fr), ("Participant", "Information needed"),
  [Bell], [The intended contact, outstanding encrypted message and a way to match the eventual receipt to that particular message.],
  [Relay], [The sending and receiving addresses, the encrypted copy, when it expires and evidence of who may collect or acknowledge it.],
  [Watson], [The verified contact, the state needed to read the message and a way to recognise a delivery he has already processed.])

#note[If Watson gets the message but his receipt is lost, the same message is both processed at one end and outstanding at the other. This is the case I need to reproduce when testing retries.]
#pagebreak()

#section[Objectives and success criteria]
#intro[I have kept the objectives numbered so I can refer back to the same requirement in the design, tests and evaluation. These first checks follow a message from setting up a new identity to collecting a waiting copy.]

#matrix("Identity, contact verification and delayed delivery", (15mm, 1fr, 1.62fr), ("ID", "Objective", "How I can check it"),
  objective("O01"), [Create an identity without personal registration details.], [Create and use two profiles. They must have different identifiers and require no real name, phone number, email address or existing account.],
  objective("O02"), [Exchange end-to-end encrypted text through the relay.], [Send known text in both directions. Compare the recovered text exactly. Check that the forwarded payload is encrypted and the relay has no message decryption keys.],
  objective("O03"), [Reject tampered messages.], [Change one byte of a valid message. The recipient must display no text and return no receipt for it. The original message must still work.],
  objective("O04"), [Verify a contact key through a trusted channel.], [Try a wrong fingerprint, then the independently supplied one. Only the second should verify the contact. Reopen the profile and check the same key is trusted.],
  objective("O05"), [Block sending after an unexpected contact key change.], [Substitute another key. Check for a warning. Cancel verification and restart. Sending must stay blocked. Verify the replacement, start a fresh chat and send again.],
  objective("O06"), [Deliver an accepted message to an offline recipient.], [Disconnect Watson after setup. Bell sends a message, waits for acceptance and closes Vayu. With the relay still running, Watson must recover the text on returning before 14 days have elapsed.],
  objective("O07"), [Remove queued ciphertext on acknowledgement or expiry.], [Acknowledge one of two messages. Only that copy should disappear. Separately, use a controlled clock to allow collection just before 14 days and refuse it at the deadline. Check the expired copy is gone.])

#note[*O02*  /  Failing to find a phrase in a sample of traffic would tell me very little on its own. I also need to follow where the keys are held and where encryption and decryption take place.]
#pagebreak()

#section[Delivery, privacy and usability]
#intro[For the remaining checks I need to interrupt a working conversation, try the wrong identity and use Vayu from separate networks. The last check also needs somebody who has never used the interface before.]

#matrix("Recovery, ownership and the user interface", (15mm, 1fr, 1.62fr), ("ID", "Objective", "How I can check it"),
  objective("O08"), [Distinguish relay acceptance from recipient confirmation.], [Compare an interrupted send, a queued message with Watson offline and a verified receipt. Bell must be able to tell the three outcomes apart. A missing reply cannot count as acceptance.],
  objective("O09"), [Display a retried delivery at most once.], [Stop Watson's receipt and retry the same delivery after reopening. Watson should see one copy across the two sessions. Typing the words again should produce a second message.],
  objective("O10"), [Restrict collection and acknowledgement to the mailbox owner.], [Try another profile's key and replay a previous login proof. Try a receipt from a different mailbox. None should release or remove the waiting copy. The owner must still be able to collect and acknowledge it.],
  objective("O11"), [Hide the clients' originating IP addresses from the remote relay.], [Use two separate networks. Inspect the relay's peer addresses, logs and the fields sent by Vayu. Neither client's originating address should appear.],
  objective("O12"), [Stop remote messaging if Tor is unavailable.], [Stop Tor before login and during a chat. Try sending and reconnecting. Trace the client's socket attempts and check it never contacts the relay directly.],
  objective("O13"), [Protect saved keys and conversation state.], [Check that a wrong passphrase leaves the database locked and unchanged. Reopen it with the correct one and continue the same exchange.],
  objective("O14"), [Make it easy to add a contact, switch chats and see who will receive a message.], [Verify two contacts, switch mid-draft, receive a reply and resize the terminal. Check both drafts, the displayed recipient, the text each contact receives and the two delivery labels.])

#note[*O14 and first-time use*  /  I checked the two-contact workflow with automated input. I still need to observe whether a new user can do it unaided and explain what Queued and Confirmed mean. The first-time trial I originally planned has not taken place.]
