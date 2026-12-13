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
