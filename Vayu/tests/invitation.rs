//! Checks public invitation encoding and authentication before contact handling.

use vayu::{Error, invitation::Invitation};

/// ### Refuse malformed, oversized and unsupported invitation tokens
#[test]
fn rejects_invalid_invitation_encoding() {
    for text in ["vayu2:", "vayu3:AAAA", "vayu1:AAAA", "vayu2:not base64!", "vayu2:AA==", "vayu2:AA"] {
        assert!(matches!(Invitation::parse(text), Err(Error::InvalidInvitation)));
    }
    let oversized = format!("vayu2:{}", "A".repeat(100_000));
    assert!(matches!(Invitation::parse(&oversized), Err(Error::InvalidInvitation)));
}

/// ### Authenticate both identity fields and the key package inside the invitation
#[cfg(feature = "sqlcipher")]
#[test]
fn validates_the_signed_credential_and_key() -> vayu::Result<()> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use vayu::profile::Profile;

    let directory = tempfile::tempdir()?;
    let mut profile = Profile::create(directory.path(), "fixture passphrase")?;
    let token = Invitation::share(&mut profile)?;
    let invitation = Invitation::parse(&token)?;
    assert!(invitation.mailbox_address() == profile.mailbox_address());
    assert_eq!(invitation.public_key(), profile.contact_key()?);

    let original = URL_SAFE_NO_PAD.decode(token.strip_prefix("vayu2:").unwrap()).unwrap();
    // The old route is unsigned. Even a changed route cannot redirect the mailbox.
    for route in [1_u64, u64::MAX] {
        let mut legacy = route.to_be_bytes().to_vec();
        legacy.extend_from_slice(&original);
        let old = Invitation::parse(&format!("vayu1:{}", URL_SAFE_NO_PAD.encode(legacy)))?;
        assert!(old.mailbox_address() == profile.mailbox_address());
        assert_eq!(old.key_package(), invitation.key_package());
    }
    for offset in [0, 16] {
        let mut altered = original.clone();
        altered[offset] ^= 1;
        let token = format!("vayu2:{}", URL_SAFE_NO_PAD.encode(altered));
        assert!(matches!(Invitation::parse(&token), Err(Error::InvitationIdentityMismatch)));
    }
    let mut altered = original;
    *altered.last_mut().unwrap() ^= 1;
    let token = format!("vayu2:{}", URL_SAFE_NO_PAD.encode(altered));
    assert!(matches!(Invitation::parse(&token), Err(Error::OpenMls { .. })));
    Ok(())
}
