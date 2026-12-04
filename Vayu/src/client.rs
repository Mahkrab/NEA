//! Owns one client's MLS identity, private key packages and conversation.
//!
//! Each client uses a separate in-memory OpenMLS provider. Callers must verify
//! contact signing keys through a trusted channel before passing them to
//! [`Client::invite`] or [`Client::join`].

use openmls::prelude::{
    BasicCredential, Ciphersuite, ContentType, CredentialWithKey, KeyPackage, KeyPackageIn,
    MlsGroup, MlsGroupCreateConfig, MlsGroupJoinConfig, MlsMessageBodyIn, MlsMessageIn,
    OpenMlsProvider, OpenMlsRand, ProcessedMessageContent, ProtocolVersion, StagedWelcome,
    WireFormat,
    tls_codec::{Deserialize, Serialize},
};
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::OpenMlsRustCrypto;

const CIPHERSUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;

pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// A client with its own in-memory provider and at most one conversation.
///
/// The provider retains private key-package material and group state for this
/// process. Public keys, key packages and MLS messages can be exchanged as bytes.
pub(super) struct Client {
    provider: OpenMlsRustCrypto,
    signer: SignatureKeyPair,
    credential: CredentialWithKey,
    group: Option<MlsGroup>,
}

impl Client {
    /// Generates a signing key and an opaque identifier for a new client.
    pub(super) fn new() -> Result<Self> {
        let provider = OpenMlsRustCrypto::default();
        let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm())?;
        signer.store(provider.storage())?;
        let credential = CredentialWithKey {
            credential: BasicCredential::new(provider.rand().random_vec(16)?).into(),
            signature_key: signer.public().into(),
        };
        Ok(Self {
            provider,
            signer,
            credential,
            group: None,
        })
    }

    /// Returns the public signing key to verify through a trusted channel.
    pub(super) fn contact_key(&self) -> &[u8] {
        self.signer.public()
    }

    /// Publishes a fresh key package as bytes and keeps the private material locally.
    ///
    /// The recipient of these bytes must verify the signing key independently.
    pub(super) fn key_package(&self) -> Result<Vec<u8>> {
        let bundle = KeyPackage::builder().build(
            CIPHERSUITE,
            &self.provider,
            &self.signer,
            self.credential.clone(),
        )?;
        Ok(bundle.key_package().tls_serialize_detached()?)
    }

    /// Starts a conversation with the holder of an independently verified signing key.
    ///
    /// Returns the serialised Welcome for that contact. `expected_key` must be
    /// obtained through an authenticated channel independent of the key package.
    ///
    /// # Errors
    ///
    /// Returns an error if a conversation exists, the package fails validation,
    /// its cipher suite or signing key differs, or group creation fails.
    pub(super) fn invite(&mut self, key_package: &[u8], expected_key: &[u8]) -> Result<Vec<u8>> {
        if self.group.is_some() {
            return Err("The client already has a conversation".into());
        }
        let package = KeyPackageIn::tls_deserialize_exact(key_package)?
            .validate(self.provider.crypto(), ProtocolVersion::Mls10)?;
        if package.ciphersuite() != CIPHERSUITE {
            return Err("The key package uses an unexpected cipher suite".into());
        }
        if package.leaf_node().signature_key().as_slice() != expected_key {
            return Err("The key package signing key does not match the verified contact".into());
        }

        let config = MlsGroupCreateConfig::builder()
            .ciphersuite(CIPHERSUITE)
            .use_ratchet_tree_extension(true)
            .build();
        let mut group = MlsGroup::new(
            &self.provider,
            &self.signer,
            &config,
            self.credential.clone(),
        )?;
        let (_, welcome, _) = group.add_members(&self.provider, &self.signer, &[package])?;
        let bytes = welcome.tls_serialize_detached()?;
        group.merge_pending_commit(&self.provider)?;
        self.group = Some(group);
        Ok(bytes)
    }

    /// Joins a two-member group after checking its members against the local and verified keys.
    ///
    /// `expected_key` must be the inviter's independently verified signing key.
    /// Staging a Welcome may consume its key package even if later checks fail.
    ///
    /// # Errors
    ///
    /// Returns an error if a conversation exists, the Welcome cannot be staged,
    /// its members or cipher suite differ, or the group cannot be stored.
    pub(super) fn join(&mut self, welcome: &[u8], expected_key: &[u8]) -> Result<()> {
        if self.group.is_some() {
            return Err("The client already has a conversation".into());
        }
        let message = MlsMessageIn::tls_deserialize_exact(welcome)?;
        let MlsMessageBodyIn::Welcome(welcome) = message.extract() else {
            return Err("Expected an MLS Welcome".into());
        };
        let config = MlsGroupJoinConfig::builder()
            .use_ratchet_tree_extension(true)
            .build();
        let staged = StagedWelcome::new_from_welcome(&self.provider, &config, welcome, None)?;
        let own_key_matches = staged
            .own_leaf_node()
            .is_some_and(|leaf| leaf.signature_key().as_slice() == self.contact_key());
        if staged.group_context().ciphersuite() != CIPHERSUITE
            || staged.members().count() != 2
            || !own_key_matches
            || staged.welcome_sender_index() == staged.own_leaf_index()
            || staged.welcome_sender()?.signature_key().as_slice() != expected_key
        {
            return Err("The Welcome does not match the expected conversation".into());
        }
        self.group = Some(staged.into_group(&self.provider)?);
        Ok(())
    }

    /// Encrypts UTF-8 text in the client's conversation and returns the MLS message bytes.
    ///
    /// # Errors
    ///
    /// Returns an error if there is no active conversation or OpenMLS cannot
    /// create or serialise the message.
    pub(super) fn encrypt(&mut self, text: &str) -> Result<Vec<u8>> {
        let group = self.group.as_mut().ok_or("No active conversation")?;
        let message = group.create_message(&self.provider, &self.signer, text.as_bytes())?;
        Ok(message.tls_serialize_detached()?)
    }

    /// Returns UTF-8 text only after OpenMLS authenticates and decrypts the message.
    ///
    /// # Errors
    ///
    /// Returns an error for a missing conversation, invalid or unauthenticated
    /// input, a non-application message, or plaintext that is not UTF-8.
    pub(super) fn receive(&mut self, bytes: &[u8]) -> Result<String> {
        let group = self.group.as_mut().ok_or("No active conversation")?;
        let message = MlsMessageIn::tls_deserialize_exact(bytes)?.try_into_protocol_message()?;
        if message.wire_format() != WireFormat::PrivateMessage
            || message.content_type() != ContentType::Application
        {
            return Err("Expected an encrypted application message".into());
        }
        let processed = group.process_message(&self.provider, message)?;
        let ProcessedMessageContent::ApplicationMessage(application) = processed.into_content()
        else {
            return Err("Expected an application message".into());
        };
        Ok(String::from_utf8(application.into_bytes())?)
    }
}

#[cfg(test)]
#[path = "../tests/unit/client.rs"]
mod tests;
