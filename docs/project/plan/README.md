# NEA Project plan

### Milestone 1: Core encrypted messenger

Demonstrate encrypted text exchange between two local clients, verify contacts and check protected client storage.

- Phase 1: Check an in-memory OpenMLS exchange between two independent clients.
- Phase 2: Add protected client profiles and verified contacts.
- Phase 3: Forward encrypted messages through a local relay.
- Phase 4: Add the command-line workflow and demonstrate the complete exchange.
- Phase 5: Test the milestone against its objectives and record the results.

### Milestone 2: Authenticated mailboxes

- Phase 1: Give each profile a stable mailbox address tied to a key it controls. Save a contact's address when I verify their key.
- Phase 2: Have the client prove ownership to the relay when registering the mailbox and each time it reconnects.
- Phase 3: Forward encrypted messages to the mailbox owner's current connection. Report the recipient as unavailable while they're offline.
- Phase 4: Have the CLI reconnect to the mailbox and resume a saved chat without repeating `/share` or `/add`.
- Phase 5: Check that another profile can't take over the mailbox or reuse an old proof. Reconnect the owner and test messaging in both directions.

### Milestone 3: Delay-tolerence

Once Bell and Watson have started a chat, I want Bell to be able to send a message, close Vayu and have Watson collect it later. The relay needs to stay running as it holds the queue in memory.

- Phase 1: Queue encrypted messages for offline mailboxes. Limit the space they can use, expire them 14 days after acceptance and tell the sender whether the relay took the message.
- Phase 2: Let the mailbox owner collect waiting messages in order on reconnecting, before new messages arrive. Keep each copy until receipt or expiry.
- Phase 3: Give each message an identifier. Have the recipient confirm receipt after processing it and let the relay remove only the confirmed copy.
- Phase 4: Retry interrupted deliveries without displaying a message twice. Show the sender when the recipient has confirmed receipt.
- Phase 5: Check [objectives O06 to O10](/docs/project/analysis/README.md#objectives-and-success-criteria). Test a delayed exchange, the 14-day boundary, a lost reply and attempts to collect or confirm someone else's messages.

### Milestone 4: Anonymous remote messaging

I want Bell and Watson to carry on the same chat from different networks without the relay seeing either of their IP addresses. I'll use a separately installed Tor service on each client. If Tor is unavailable, Vayu must stop remote messaging. The relay can still see mailbox addresses, message sizes and timing.

- Phase 1: Set up a [Tor onion service](https://community.torproject.org/onion-services/setup/) for the existing relay. Check that I can reach it through Tor while the relay itself only listens on loopback.
- Phase 2: Check the relay's onion address through a trusted channel. Pass it to [Tor's local SOCKS proxy](https://spec.torproject.org/socks-extensions.html) without a local DNS lookup. Log in to both mailboxes and exchange an encrypted message each way.
- Phase 3: Save the checked address once per profile so I can reopen the chat with just `vayu`. Keep local testing separate. A missing or invalid remote address must stop the connection.
- Phase 4: Check [O12](/docs/project/analysis/README.md#objectives-and-success-criteria) by stopping Tor before login and during a chat. Try sending, reopening and retrying. Check that Vayu reports the failure and makes no direct connection or local DNS request.
- Phase 5: Check [O11](/docs/project/analysis/README.md#objectives-and-success-criteria) with Bell and Watson on separate networks. Have Bell send a message and close Vayu, then let Watson collect it later. Check that Bell gets the receipt when he returns. Inspect the relay's connections, message fields and logs for either client's originating IP address.

### Milestone 5: Terminal interface and conversation management

I want to be able to add Watson and Holmes, move between their chats and always see who I'm writing to. I should be able to use the [terminal interface](/docs/project/design/README.md#terminal-interface) with a mouse or keyboard.

- Phase 1: Open a full-screen terminal interface after login. Keep the current chat working and separate incoming messages, delivery updates and errors from the text I'm typing.
- Phase 2: Add a contact list and guide both people through exchanging invitations, verifying fingerprints and starting a chat. Let me cancel without changing the open chat.
- Phase 3: Support several one-to-one chats in a profile. Keep the existing chat and pending messages when upgrading. Check that messages, retries and receipts reach the right conversation even when another is open.
- Phase 4: Keep a draft and scroll position for each chat during the session. Show unread messages and make it easy to find a chat, edit a message before sending and see who will receive it.
- Phase 5: Check [O14](/docs/project/analysis/README.md#objectives-and-success-criteria) with two contacts. Switch chats mid-draft, receive a message while typing, resize the terminal and reconnect. Check who receives each message and how its delivery status changes. Fix any problems and repeat the checks.

### Milestone 6: Distributed relay network (optional)

Explore whether messages can be made available through more than one relay.

- Phase 1: Assess a suitable distribution approach.
- Phase 2: Prototype relay coordination.
- Phase 3: Test delivery and failure handling.
- Phase 4: Evaluate the privacy and complexity trade-offs.

### Milestone 7: De-reliance on librarys (optional)

Explore a smaller reliance on libraries without replacing established cryptography with my own.

- Phase 1: Identify a suitable non-cryptographic component.
- Phase 2: Design a replacement.
- Phase 3: Implement and compare it with the existing component.
- Phase 4: Test and evaluate the trade-offs.

### Milestone 8: Portable storage (optional)

Investigate running Vayu with its profile on removable storage.

- Phase 1: Identify files written during use.
- Phase 2: Support an external profile location.
- Phase 3: Check temporary files, logs and operating system writes.
- Phase 4: Test portability and document remaining traces.

### Milestone 9: Direct peer messaging (optional)

Explore direct delivery between connected clients.

- Phase 1: Assess the privacy and connection requirements.
- Phase 2: Prototype direct connections.
- Phase 3: Exchange encrypted messages between peers.
- Phase 4: Test availability and compare with relay delivery.

(optional milestone numbers are not in any particular order)
