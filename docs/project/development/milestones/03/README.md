# Milestone 3 development

## Phase 1: queueing messages while a contact is offline

When Bell closed Vayu, Watson still had his address and their chat, but sending a message gave him `The recipient is unavailable on the relay`. I changed the [relay](/Vayu/src/relay/server.rs) to keep the encrypted message in memory when it can't find a connection for Bell.

I kept the Welcome separate. If I run `/chat` while Bell is offline, I want to be able to try again with the same invitation when he comes back.

I used a [queue](/Vayu/src/relay/queue.rs) with the oldest message at the front. Once I reach a message that's less than 14 days old, I can stop checking as everything behind it arrived at the same time or later.

```rust
while let Some(oldest) = self.messages.front()
    && now.duration_since(oldest.accepted_at) >= RETENTION
{
    self.payload_bytes -= oldest.bytes.len();
    self.messages.pop_front();
}
```

### What I checked

In the [queue tests](/Vayu/tests/unit/queue.rs) I put a message for Bell between two for Watson. I checked that Watson's two messages still matched the original encrypted bytes and that he could decrypt both in order. I also moved the test clock to one nanosecond before the 14-day limit, then to the limit itself. Only the first message expired.

I [filled a mailbox](/Vayu/tests/relay.rs) with 64 messages. The relay refused the 65th. Once the recipient connected, I could still send a live message on the same connection. Restarting the relay cleared the queue.

In the [terminal test](/Vayu/tests/cli.rs) Watson now sees `Relay queued the message in memory. Collection is not available yet.` Next I'll have Bell's client collect his messages when he reconnects.

## Phase 2: collecting messages on reconnect

I wanted Bell to be able to send a message and close Vayu before Watson came back. Watson already proves which mailbox he owns when he logs in, so I used that address to [find his waiting messages](/Vayu/src/relay/queue.rs). He only has to unlock his profile.

I had to consider what would happen if Bell sent another message just as Watson reconnected. I kept the [relay's write lock](/Vayu/src/relay/server.rs) on Watson's connection until it had sent the waiting messages. That way the new one couldn't jump ahead.

```rust
peer.write_locked(Kind::Registered, &[])?;
for message in waiting {
    if let Some(bytes) = message.payload_at(Instant::now()) {
        peer.write_locked(Kind::Payload(PayloadKind::Message, mailbox), bytes)?;
    }
}
```

### What I checked

I [filled Watson's mailbox](/Vayu/tests/terminal/resume.rs) and closed Bell's client before opening Watson's. I'd changed one byte of the first encrypted message. Vayu rejected it and displayed the other 63 in order.

I also [tried the wrong key and an old login proof](/Vayu/tests/unit/relay.rs) while a message was waiting. Neither worked. Watson could still collect it, decrypt it and read it before Bell's next live message. In the [expiry test](/Vayu/tests/unit/queue.rs) a message selected just before its 14 days were up was no longer available to send at the deadline.

When I [connected twice](/Vayu/tests/relay.rs), the relay sent the queued messages both times. It still has no way of knowing which ones Watson's client accepted. Next I'll add message identifiers and receipts.

## Phase 3: confirming receipt

Watson could collect a message, close Vayu and have the relay send it straight back to him the next time he logged in. I needed to know which messages his client had managed to process.

I added a [signed receipt](/Vayu/src/relay/receipt.rs). I used the hash of the encrypted message as its [identifier](/docs/project/design/README.md#confirming-receipt), so Watson and the relay can work it out independently. I could then remove one message at a time.

I already had a function that checks the message and saves the new conversation state. I used it before creating the receipt so a failed database write leaves the message waiting.

```rust
let text = self.receive(ciphertext)?;
Ok((text, Receipt { profile: self, id: MessageId::from_ciphertext(ciphertext) }))
```

### What I checked

I went back to the [test with 64 messages](/Vayu/tests/terminal/resume.rs). This time I reconnected Watson once more after he'd received the 63 valid messages. The only one the relay sent back was the one I'd damaged.

I also [blocked a database commit](/Vayu/tests/unit/profile.rs). The client returned an error and I could still process the message once I'd released the lock.

In the [relay tests](/Vayu/tests/relay/receipts.rs) I tried confirming a message from another mailbox, changing the identifier and reusing a receipt from an earlier login. Both messages stayed in the queue. When I sent a valid receipt for the first message twice, the second message was still waiting.

Bell still only sees whether the relay accepted his message. Next I'll work on getting the confirmation back to him and handling a lost receipt.

## Phase 4: retrying a message and confirming delivery

If Bell loses his connection after sending “Hello”, he can't tell whether Watson received it. Typing “Hello” again would give Watson two messages if the first one got through.

I saved the [original encrypted message](/Vayu/src/profile/delivery.rs) in Bell's profile so Vayu can retry it when he reopens the chat. I also kept a copy on the relay until receipt or expiry, even when Watson was online. This means a full mailbox can now refuse a live message too.

I changed [Watson's client](/Vayu/src/cli/session.rs) so it can send another receipt without printing the same message twice.

```rust
let (text, receipt) = self.profile.receive_with_receipt(bytes)?;
if let Some(text) = text {
    println!("{}: {}", display(&name), display(&text));
}
```

### What I checked

In the [restart test](/Vayu/tests/terminal/resume.rs) I stopped after Watson's client had processed the message but before it sent the receipt. I restarted the relay and reopened both profiles. Bell saw `Message #1: recipient confirmed receipt.` Watson's terminal stayed quiet. When I deliberately sent the same words again, they appeared once and Bell got a receipt for message #2.

I also closed Bell's client before Watson collected a message. By the time Bell came back, Watson was offline again. The [relay](/Vayu/src/relay/confirmations.rs) returned the signed receipt it had kept. Running `/retry` then gave me `No messages awaiting confirmation.`

Next I'll check the whole exchange against [objectives O06 to O10](/docs/project/analysis/README.md#objectives-and-success-criteria).

## Phase 5: testing an interrupted conversation

If Bell closes Vayu just after pressing Enter, I can't tell from his terminal whether the message reached the relay. I needed a way to break the connection at a particular point in the exchange.

I put a [test socket](/Vayu/tests/terminal/interrupted.rs) between the clients and the local relay. On the first attempt I stopped Bell's message. On the second I let it through and kept the relay's reply. I compared the two messages before passing the second one on. Here, `3` is the [frame type](/Vayu/src/relay/frame.rs) for an encrypted message.

```rust
let retry = frame(&mut bell, 3)?;
assert_eq!(retry, original);
relay.write_all(&retry)?;
```

The encrypted bytes matched. Watson saw “Did you get this?” once. I then stopped his receipt. When I reopened both clients, Bell got his confirmation and the next line Watson saw was “Still there?”.

I've recorded the [results for O06 to O10](/docs/project/testing/README.md#milestone-3-delayed-delivery). I kept the relay running on the same machine throughout this exchange. I still need to test Vayu across separate networks.
