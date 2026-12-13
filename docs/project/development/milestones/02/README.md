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
