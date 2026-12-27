#import "../template.typ": *
#chapter[Analysis]
#section[Problem description]
#intro[My aim for Vayu is to let two people exchange encrypted messages even when they connect at different times, without either of them having to give the service a name, phone number or email address.]

#sub[Intended users]
I originally had journalists, whistleblowers and “spies” in mind. I'll concentrate on a journalist and a confidential source, as even the fact that the two are in contact could be sensitive, regardless of what the message says.

I've borrowed the names Bell and Watson from Alexander Graham Bell's first telephone call to Thomas Watson in 1876. #anchor(1) In my example Bell is the source and Watson is the journalist. Unfortunately for Bell, the last thing he wants to do is ring Watson up.

Bell has ten minutes with his laptop before he has to leave. He's spotted a mistake in a document he gave Watson yesterday and needs to send him the correction, “Don't publish the figures on page 4”. Watson is in a different time zone and may well be asleep. By the time he gets to work, Bell could be away from his laptop for the rest of the day.

#sub[Leaving a message]
One of the more interesting examples of delayed delivery I came across was NASA's work on communicating with *spaceships* when contact with the ground is intermittent. With delay-tolerant networking, a computer on the route can store data until there's a connection over which to forward it. #anchor(2) A server acting as a *relay* could do much the same for Bell, provided he can leave a copy there without giving whoever runs the server the means to read it.

Suppose Bell loses his connection just as he presses Send. The correction may never have left his laptop, or the relay may have accepted it and lost the connection before it could tell him. Bell could be looking at exactly the same error in either case.

I'd like Bell to be able to try again without making Watson think he's being chased up. Equally, Bell might get fed up waiting and deliberately send the same warning an hour later. Comparing the words would make those two cases indistinguishable.

#pagebreak()
#section[Background and investigation]
#sub[Agreeing how to read a message]
With Atbash, the first letter of the Hebrew alphabet swaps with the last, the second with the second to last and so on. Once both people know the rule, either can read the other's message. Unfortunately, so can anybody else who knows the rule. #anchor(3)

By the Second World War the Germans were using Enigma machines with rotors to change the substitution as the operator typed. The machines at either end still had to agree on their settings. #anchor(4) Bell and Watson have a similar practical difficulty if they want to use a shared secret. They need a safe way of agreeing on it in the first place.

In 1977, Ron Rivest, Adi Shamir and Leonard Adleman described RSA, a system in which Watson could publish an encryption key whilst keeping the corresponding decryption key private. #anchor(5) Phil Zimmermann brought public-key encryption to personal email with the release of Pretty Good Privacy (PGP) in 1991. #anchor(6) I particularly like his comparison between an encrypted email and a letter inside an envelope. Wanting privacy doesn't make a conversation suspicious. #anchor(7)

Publishing a key leaves Bell with one fairly awkward problem. Anybody could put Watson's name above a different key.

#sub[How I researched the problem]
I followed the same correction through the published instructions for contacting a newsroom and for messaging somebody directly. I used the developers' protocol descriptions and library documentation to work out where each copy could be read, then looked at what the clients would have to remember if either person disconnected.

For example, Signal's help pages explain what the tick marks mean to Bell. Its description of linked devices explains how a copy can still be waiting on the server after Watson has read the message. I needed both descriptions to make sense of the same delivery. #anchor(18) #anchor(19)

The comparisons describe the published behaviour of the services. I haven't independently assessed their security. Bell and Watson are examples of intended users and their circumstances are assumptions.

#include "existing-systems.typ"

#pagebreak()
#section[Scope and assumptions]
#intro[I'm concentrating on private text conversations between people who can arrange an introduction. If Bell had no way of reaching Watson in the first place, the newspaper's SecureDrop page would still have a considerable advantage.]

#sub[Using more than one chat]
I want to be able to use Vayu from a terminal on a laptop, with one device per person and a separate conversation for each contact. Bell and Watson can both be online once to set up the chat and can compare the fingerprints of their signing keys through an independently trusted channel.

Suppose Bell starts a message to Watson, switches to another journalist, Holmes, and receives a reply from Watson whilst he's typing. If the reply brings Watson's chat to the front, Bell could press Enter before he notices the change. The incoming message must leave Holmes selected and both drafts intact. Bell needs to see the intended recipient beside the text he's about to send.

#sub[Information that has to survive a disconnection]
#matrix("Information needed between visits", (28mm, 1fr, 1fr), ("Where", "What needs to remain", "Reason for keeping it"),
  [Bell's device], [Private keys, verified contacts, chat state and outstanding encrypted messages.], [Recognise Watson, resume the chat and retry a particular send.],
  [Relay], [Mailbox addresses, waiting ciphertext, its expiry and evidence of receipt.], [Route a message whilst Bell is away and account for a lost reply.],
  [Watson's device], [Keys and chat state of his own, plus a record of messages already accepted.], [Read a new message or recognise an earlier delivery after reopening.])

I want both people to unlock their saved information with a passphrase. Continuing a conversation doesn't require a permanent readable transcript. The cost is that Watson can't rely on looking up yesterday's wording after he closes the application. Drafts only need to survive switching chats during that session.

#sub[Limits of privacy]
I assume both people control their devices whilst the conversation is open, trust their local Tor software and have checked the relay's onion address independently. Watson can copy anything he can read. I can't promise recovery of lost private keys, removal of every trace from a computer or protection from an observer comparing traffic at both ends of the network.

#pagebreak()
#section[Findings and requirements]
#intro[Watson needs to be able to come back for his mail. The very thing that makes this convenient, a stable mailbox address, also gives the relay a way of linking his visits.]

I want the relay to be able to operate without either person's real name, originating IP address or message decryption keys. It can still associate the two mailbox addresses and observe message sizes and times. If Bell needs to conceal even the association between two pseudonyms from the service, this arrangement won't suit him.

I'm relying on the relay to enforce mailbox access, honour expiry and forward accepted messages whilst it's running. A dishonest operator could keep a copy or discard it early. Bell and Watson should still be able to keep the text private and check a receipt independently of that operator.

#matrix("How the investigation informs the objectives", (1fr, 1.16fr, 28mm), ("Evidence", "Requirement", "Objectives"),
  [Signal distinguishes registration from contact by username. Tor can conceal the origin of a connection.], [Require no personal registration details and stop remote messaging if the private route fails.], [#goal("O01") #goal("O11") #goal("O12")],
  [SecureDrop can handle readable uploads. Authenticated encryption detects alterations.], [Protect text before it leaves either device. Reject altered messages without confirming them.], [#goal("O02") #goal("O03")],
  [Briar links can arrive by email. Signal flags a change of key.], [Check identities independently and suspend outstanding sends if a verified key changes.], [#goal("O04") #goal("O05")],
  [Briar Mailbox needs a spare device. Signal and Session limit retention.], [Allow collection without the sender or a spare phone. Bound the lifetime of the relay copy.], [#goal("O06") #goal("O07")],
  [Bramble distinguishes messages by identifier. Session remembers earlier deliveries.], [Distinguish an uncertain send from a receipt and recognise a retry after restarting.], [#goal("O08") #goal("O09")],
  [SSH ties proof of possession to a session.], [Require fresh proof of mailbox ownership and check each acknowledgement.], [#goal("O10")],
  [OpenMLS needs saved group state. Session protects its local database.], [Protect the data needed to resume each conversation.], [#goal("O13")],
  [Bell could send a draft to Holmes by mistake or misinterpret a receipt.], [Keep drafts separate and make the recipient and delivery state clear to a new user.], [#goal("O14A") #goal("O14B")])

#pagebreak()
#section[Modelling an interrupted send]
#intro[Bell presses Send and loses his connection. From his point of view the correction is still outstanding, even if Watson is already looking at it.]

#matrix("Three histories behind the same error", (1fr, 1.12fr), ("What actually happened", "Effect of retrying the original message"),
  [The correction never left Bell's laptop.], [The retry could be Watson's only chance of receiving it.],
  [The relay accepted the correction but Bell missed its response.], [The relay may already hold a copy. A repeat mustn't extend its deadline.],
  [Watson's device accepted the correction but Bell has no receipt.], [Watson could receive a second copy and mistake it for a reminder.])

#sub[Two identical warnings]
I'll call the original correction *A*. If Bell deliberately sends the same words an hour later to chase Watson up, I'll call that *B*. Bell could equally have waited an hour before retrying A, so neither the words nor the time between attempts would allow Watson to tell them apart.

#fig([Watson's device can acknowledge an exact repeat even if it no longer has the original message key. An altered copy must pass authentication in its own right.])[
  #grid(columns: (1fr, 1fr), gutter: 7pt,
    grid.cell(colspan: 2, panel([A copy of A arrives], [Watson's device compares it with the messages it has already authenticated.], dark: true)),
    align(center, sans([↓  First delivery], color: teal, weight: "bold")),
    align(center, sans([↓  Recognised repeat], color: teal, weight: "bold")),
    panel([Check the new message], [Only on success, remember A, show the text and confirm receipt.]),
    panel([Leave the chat alone], [Confirm A again without displaying it twice.]),
    grid.cell(colspan: 2, panel([B arrives later], [The same text belongs to a new message, so Watson sees the reminder too.])))
]

A hash function $H$ gives me a way to model this distinction. For the encrypted bytes $C_A$, the identifier would be $I_A = H(C_A)$. Retransmitting those bytes preserves the identifier. Encrypting a fresh message with a new message key gives a different ciphertext and, in practice, a different identifier. A hash alone says nothing about who supplied it, which is why Bell still needs to authenticate the receipt for A before accepting it.

#pagebreak()
#section[Expiry and recovery]
#intro[Bell's correction might be useless by tomorrow morning if the newspaper has already gone to print. An invitation to talk when Watson gets back from a trip could still be useful a week later.]

#sub[The relay's deadline]
I'll use 14 days as a working limit. It covers two working weeks and the weekend between them without leaving a month's worth of uncollected correspondence on somebody else's server. Session also allows 14 days from sending, whilst Signal allows up to 45. #anchor(20) #anchor(19) Whether this suits a journalist remains an assumption.

I'd measure the fortnight from first acceptance so retries can't keep a copy there indefinitely. If the relay accepts a message at $t_a$ and Watson collects at $t$, the copy must still be unacknowledged and the times must satisfy

$ 0 <= t - t_a < T, quad T = 14 times 24 times 60 times 60 = "1 209 600 seconds". $

For this to work whilst Bell is away, I'm assuming a single relay stays running throughout. If its queue fills up, Bell needs a definite refusal and the earlier messages must keep their places. I can't guarantee delivery across a relay restart. Bell could then have to reconnect before Watson gets his correction, even though the relay originally accepted it.

#sub[Different starting times]
#matrix("An example with all times measured in the same time zone", (1fr, 1.1fr, 1.1fr), ("Record", "Start of its 14 days", "End of the period"),
  [Bell's outstanding A], [1 June, 09:00 when Bell first sends A], [15 June, 09:00],
  [Relay copy of A], [1 June, 09:10 when the relay accepts A], [15 June, 09:10 unless acknowledged earlier],
  [Watson's record of A], [2 June, 12:00 if he accepts A then], [16 June, 12:00],
  [Relay's record of the receipt], [2 June, 12:01 if the receipt arrives then], [By 16 June, 12:01 or earlier if space runs out])

At 09:05 on 15 June, Bell's recovery period has ended. If Watson hasn't collected A, he still has five minutes in which to do so. If he accepted it on 2 June, the relay could still have his signed receipt long after removing the message.

An empty queue at 09:10 settles very little. Without a receipt, Bell can't tell which of those things happened. Once he's lost the original encrypted copy he can't retry A. Typing the warning again creates B, with the risk that Watson sees both.

#pagebreak()
#section[Objectives and success criteria]
#intro[I'll judge delivery from both ends of the conversation. Bell needs to know when he can close his laptop, whilst Watson needs to recognise a correction he has already received.]

#matrix("Setting up a private conversation and leaving a message", (14mm, 1fr, 1.85fr), ("ID", "Objective", "How I'll judge success"),
  objective("O01"), [Create a pseudonymous identity.], [Bell and Watson can create distinct identities and contact each other without supplying a real name, phone number, email address or existing account.],
  objective("O02"), [Keep the text private between the two devices.], [The correction and reply arrive word for word. I can trace encryption on each sending device and show that the relay has neither the readable text nor the keys needed to recover it.],
  objective("O03"), [Detect changes to a message.], [If I alter one byte of the encrypted correction, Watson's device displays no text and sends no receipt. It still accepts the original afterwards.],
  objective("O04"), [Verify each other's keys independently.], [Each person compares a fingerprint obtained separately. A mismatch blocks the chat. After a match, both can reopen the verified chat without repeating the check.],
  objective("O05"), [Block sending after a change of key.], [A replacement invitation with a different key triggers a warning. Cancelling and restarting still blocks sends and retries. Verifying the replacement permits a fresh chat without forwarding old messages to it.],
  objective("O06"), [Allow collection whilst Bell is offline.], [After setup, Watson disconnects. Bell leaves once the relay accepts his correction. With the relay still running, Watson can collect the exact text just before 14 days have elapsed without Bell reconnecting.],
  objective("O07"), [Limit retention of waiting messages.], [Acknowledging one of two messages removes only that copy. The other becomes unavailable exactly 14 days after acceptance and is cleared from the queue. A retry cannot extend its original deadline.])

#sub[Checking the deadline]
For #goal("O06") and #goal("O07") I'll compare collection immediately before the deadline with collection at the deadline using a controlled clock. Expiry concerns the copy waiting for collection. It can't remove a copy Watson has already taken away.

#pagebreak()
#sub[Interrupted delivery, privacy and everyday use]
In the following checks A is Bell's original correction and B is his deliberate reminder. I'll use the same wording for both messages.

#matrix("Recovering a conversation and interpreting its status", (15mm, 1fr, 1.85fr), ("ID", "Objective", "How I'll judge success"),
  objective("O08"), [Show what Bell can establish about each send.], [Bell can distinguish a full relay's refusal, an uncertain result, acceptance and verified receipt. A lost reply gives no false confirmation. An invalid receipt confirms nothing. A late receipt for A confirms A alone.],
  objective("O09"), [Show each message once across retries.], [I interrupt A's receipt and reopen both clients within the retry period. Watson sees A once across both sessions and Bell gets confirmation. B appears separately. After 14 days from first submission Bell can no longer retry A.],
  objective("O10"), [Restrict collection and acknowledgement to the mailbox owner.], [Another user can neither collect A nor have it removed by claiming receipt. Reusing an earlier login response fails. Watson can still collect and acknowledge A.],
  objective("O11"), [Hide both public IP addresses from the remote relay.], [With Bell and Watson on separate networks, neither originating IP address appears in the relay's connection details, application data or logs.],
  objective("O12"), [Preserve that privacy during an outage.], [I interrupt the private route before login and during a chat. A trace shows neither client contacting the remote relay directly, even when I retry.],
  objective("O13"), [Protect the saved profile.], [Keys, contacts, chat state and pending messages are encrypted on disc. A wrong passphrase leaves the profile locked and unchanged. The correct one lets Bell continue the same chat.],
  objective("O14A"), [Keep each draft with its recipient.], [Whilst Bell types to Holmes, Watson replies. The recipient and draft stay unchanged. Switching back restores Watson's draft and each person receives only their intended text.],
  objective("O14B"), [Make the workflow understandable to a new user.], [Using only the on-screen guidance, a first-time user verifies two contacts, sends each the intended text and distinguishes relay acceptance from device receipt without assuming the person has read it.])
