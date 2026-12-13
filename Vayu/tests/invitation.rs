//! Checks public invitation encoding and authentication before contact handling.

use vayu::{Error, invitation::Invitation};

/// ### Refuse malformed, oversized and unsupported invitation tokens
#[test]
fn rejects_invalid_invitation_encoding() {
    for text in ["vayu1:", "vayu2:AAAA", "vayu1:not base64!", "vayu1:AA==", "vayu1:AA"] {
        assert!(matches!(Invitation::parse(text), Err(Error::InvalidInvitation)));
    }
    let oversized = format!("vayu1:{}", "A".repeat(100_000));
    assert!(matches!(Invitation::parse(&oversized), Err(Error::InvalidInvitation)));
}

/// ### Authenticate both identity fields and the key package inside the invitation
#[cfg(feature = "sqlcipher")]
#[test]
fn validates_the_signed_credential_and_key() -> vayu::Result<()> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use vayu::{
        profile::Profile,
        relay::{LocalRelay, RelayConnection},
    };

    let relay = LocalRelay::start()?;
    let directory = tempfile::tempdir()?;
    let mut profile = Profile::create(directory.path(), "fixture passphrase")?;
    let connection = RelayConnection::connect(relay.port(), &profile)?;
    let token = Invitation::share(&mut profile, connection.route())?;
    let invitation = Invitation::parse(&token)?;
    assert_eq!(invitation.route(), connection.route());
    assert_eq!(invitation.public_key(), profile.contact_key()?);

    let original = URL_SAFE_NO_PAD.decode(token.strip_prefix("vayu1:").unwrap()).unwrap();
    for offset in [8, 24] {
        let mut altered = original.clone();
        altered[offset] ^= 1;
        let token = format!("vayu1:{}", URL_SAFE_NO_PAD.encode(altered));
        assert!(matches!(Invitation::parse(&token), Err(Error::InvitationIdentityMismatch)));
    }
    let mut altered = original;
    *altered.last_mut().unwrap() ^= 1;
    let token = format!("vayu1:{}", URL_SAFE_NO_PAD.encode(altered));
    assert!(matches!(Invitation::parse(&token), Err(Error::OpenMls { .. })));
    Ok(())
}
