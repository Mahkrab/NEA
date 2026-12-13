# Milestone 2 development

## Phase 1: stable mailbox addresses

Every time Watson reconnected, Bell needed a fresh invitation just to find him again. I started by giving each profile a [mailbox address](/docs/project/design/README.md#mailbox-addresses) that stays the same when its connection changes.

I generated a separate Ed25519 key pair and stored it in the encrypted profile. I used the public key as the address and included it in the MLS key package that Vayu signs when I run `/share`. That let me keep the same fingerprint check in `/add`. [Mailbox code](/Vayu/src/profile/mailbox.rs)

### Saving Watson's address

I changed `/add` so that once I confirm Watson's fingerprint, Vayu saves his signing key and mailbox address together. Previously it only saved his signing key. The [contact code](/Vayu/src/profile/contacts/invitations.rs) takes both values from the same invitation.

```rust
pub fn verify_invitation(&mut self, name: &str, invitation: &Invitation) -> Result<()> {
    self.save_contact(name, invitation.public_key(), Some(invitation.mailbox_address()))
}
```

I also had to account for contacts I'd already verified. Their records had no mailbox address. A fresh invitation signed with the key I'd already checked lets Vayu fill in the gap. Once there's an address on record, Vayu rejects a different one signed by that same key.

### What I checked

I started a conversation using two temporary profiles in the previous release, then opened both in the new build. The fingerprints stayed the same. Vayu rejected the old invitation because it had no mailbox address. After exchanging fresh invitations, Watson could reply in the original chat without either client asking me to check the fingerprints again.

The [mailbox tests](/Vayu/tests/mailbox.rs) confirmed that Watson's route and key package changed when he reconnected and ran `/share` again, while his address stayed the same. Changing a byte of the address broke the package signature. I also [forced a database write to fail](/Vayu/tests/unit/mailbox.rs) while replacing a contact. Vayu kept the original key and address, and the conversation still worked.

The relay still uses temporary routes, so I still need `/share` and `/add` after reconnecting. Next I'll have the client prove to the relay that it owns its mailbox.

## Phase 2: proving mailbox ownership

I could copy Watson's address straight out of his invitation. If that was all the relay asked for, I could connect as Watson. I changed the [login](/Vayu/src/relay/login.rs) so the relay gives each new connection a challenge that Watson's profile has to sign.

I already unlock my profile when I start Vayu, so I used the [mailbox key](/Vayu/src/profile/mailbox.rs) stored there. I didn't need another prompt or a key file.

```rust
let signature = profile.sign_login(challenge)?;
let proof = [profile.mailbox_address().as_bytes().as_slice(), &signature].concat();
frame::write(socket, Kind::Proof, 0, &proof)?;
```

I moved the check into the [thread for each connection](/Vayu/src/relay/server.rs). That way, if Bell connects and never answers, Watson can still log in. Until Bell passes the check, the relay won't forward anything to or from him.

### What I checked

In the [login tests](/Vayu/tests/relay/login.rs) I saved a valid answer, disconnected the owner and sent the same answer on a new connection. I disconnected first so I knew the relay couldn't be refusing me just because the mailbox was busy. It rejected the old answer and accepted a fresh one. I also tried signing with the wrong key and leaving a login unfinished. Neither got a route.

I [opened the same profile in two terminals](/Vayu/tests/cli.rs). The second told me the mailbox was already connected. I could still run `/share` in the first.

The relay now knows which mailbox owns each connection. Bell still sends to a temporary route, so I still need fresh invitations after a reconnect. Next I'll use Watson's saved address to find his current connection.

## Phase 3: sending to a mailbox

Watson used to have to send Bell a fresh invitation every time he reconnected. The only thing Bell needed from it was the new connection number. I already had Watson's address saved, so I took the number out of [new invitations](/Vayu/src/invitation.rs).

Now Bell sends the Welcome or encrypted message to Watson's mailbox. I changed the [relay](/Vayu/src/relay/server.rs) to look up the connection each time it gets a message.

```rust
let Some(&route) = registry.mailboxes.get(&mailbox) else { return Kind::Disconnected };
let Some(connection) = registry.connections.get(&route) else { return Kind::Disconnected };
```

The connection number stays inside the relay. If Watson goes offline, Bell sees `The recipient is unavailable on the relay` and can carry on using the same session.

### What I checked

In the [terminal test](/Vayu/tests/cli.rs), I closed Watson's client just before Bell ran `/chat`. The relay reported that Watson was unavailable. Once Watson came back, Bell could retry `/chat` with the same invitation. This also checked that the failed attempt hadn't left Bell with half a conversation.

I then [restarted the relay](/Vayu/tests/mailbox.rs) and connected the two profiles in reverse order. Bell now had Watson's old connection number. I sent `Welcome back` using the address saved in Bell's profile and Watson decrypted it.

The [relay tests](/Vayu/tests/relay.rs) also checked that a message sent while the recipient was offline didn't turn up later. I still have to select the contact with `/add` on the client I restart. Next I'll have it pick up the saved conversation itself.

## Phase 4: picking up a saved chat

I could reopen Bell's profile and see that he had a conversation with Watson, but I still had to paste Watson's invitation before Bell could reply. The problem was in the [CLI](/Vayu/src/cli/session.rs). It expected an invitation every time I sent a message, even though I'd already saved Watson's address.

I gave the [selected contact](/Vayu/src/cli/session/peer.rs) two possible states. A new invitation gives me the key package for `/chat`. For a saved conversation, I only need the contact's name to look up their verified mailbox. Both use the same code to send a message.

```rust
let (name, mailbox) = peer.destination(&self.profile)?;
let encrypted = self.profile.encrypt_for(name, text)?;
self.link.forward(mailbox, PayloadKind::Message, &encrypted)?;
```

### What I checked

I [closed both clients and the relay](/Vayu/tests/terminal/resume.rs), then started the relay and opened Watson's profile first. Vayu showed `Resumed conversation with Bell.` When I tried to send a message, it told me Bell was offline. Once I opened Bell's profile, I could send messages both ways without running `/share`, `/add` or `/chat` again.

I also reopened a chat with a [key change warning](/Vayu/tests/cli.rs). When I tried to send a message, Vayu asked me to check the key again. With an older contact whose address was missing, I used `/add` once and the next restart picked up the same conversation.

If the relay stops, I still have to restart the client. Messages sent while the recipient is offline aren't queued.

## Phase 5: checking who could use Watson's mailbox

I'd already checked that the relay rejected a bad signature. I wanted to see what happened to Watson's chat afterwards. If the relay closed the wrong connection when it refused a login, the test for the bad signature could still pass.

I added a [test with three temporary profiles](/Vayu/tests/unit/relay.rs). I tried to claim Watson's address with the third profile while Watson was online. The relay refused the login and Watson still received Bell's invitation. I then disconnected Watson and tried again. This time I knew the relay couldn't be refusing the login just because the mailbox was busy.

I also kept the proof the relay had accepted from Watson. I checked that the next connection got a different challenge and tried the old answer.

```rust
let (replay, fresh) = challenge(&relay)?;
assert_ne!(fresh, original);
expect_rejection(replay, &accepted_proof)?;
```

The relay rejected it. I reopened Watson's profile and carried on with the original conversation. Bell and Watson both decrypted the right messages and the third mailbox received neither.

The [test results](/docs/project/testing/README.md#milestone-2-authenticated-mailboxes) cover live delivery. I still need to check who can collect and acknowledge a message once the relay can keep it for someone who's offline.
