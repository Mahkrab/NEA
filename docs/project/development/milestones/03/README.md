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
