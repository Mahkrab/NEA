//! Owns one client's MLS identity, private key packages and conversation, but doesnt own me!
//!
//! The provider determines where OpenMLS keeps its state. The profile supplies
//! the contact key and wraps persistent changes in a database transaction.

#[cfg(test)]
#[path = "../tests/unit/client.rs"]
mod tests;

use openmls::prelude::{
    BasicCredential, Ciphersuite, ContentType, CredentialWithKey, GroupId, KeyPackage, KeyPackageIn, MlsGroup,
    MlsGroupCreateConfig, MlsGroupJoinConfig, MlsMessageBodyIn, MlsMessageIn, OpenMlsRand, ProcessedMessageContent,
    ProtocolVersion, StagedWelcome, WireFormat, OpenMlsCrypto, KeyPackageBuilder,
    tls_codec::{Deserialize, Serialize},
};
use openmls_basic_credential::SignatureKeyPair;
use openmls::storage::OpenMlsProvider;

use crate::{Error, Result};

/// ### MLS cipher suite used for identities and conversations
const CIPHERSUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;

/// ### Validate the encoding, signature, lifetime and cipher suite of an MLS key package
pub(super) fn validate_package(crypto: &impl OpenMlsCrypto, bytes: &[u8]) -> Result<KeyPackage> {
    let package = KeyPackageIn::tls_deserialize_exact(bytes)
        .map_err(|error| Error::openmls("decode the key package", error))?
        .validate(crypto, ProtocolVersion::Mls10)
        .map_err(|error| Error::openmls("validate the key package", error))?;
    if package.ciphersuite() != CIPHERSUITE {
        return Err(Error::UnsupportedKeyPackageCipherSuite);
    }
    Ok(package)
}

/// ### Client identity and conversation
///
/// Owns an MLS identity and at most one conversation backed by its provider.
pub(super) struct Client<P> {
    provider: P,
    signer: SignatureKeyPair,
    identifier: Vec<u8>,
    group: Option<MlsGroup>,
}

/// ### Manage client identity and MLS conversation state
impl<P: OpenMlsProvider> Client<P>
where
    P::StorageError: Send + Sync + 'static,
    <P::RandProvider as OpenMlsRand>::Error: Send + Sync + 'static,
{
    /// ### Create a client identity
    ///
    /// #### Arguments
    ///
    /// * `provider` - Supplies randomness and storage for the identity
    ///
    /// #### Errors
    ///
    /// * [`Error::OpenMls`] if signing key generation, storage or random generation fails
    pub(super) fn create(provider: P) -> Result<Self> {
        let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm())
            .map_err(|error| Error::openmls("generate the profile signing key", error))?;
        signer
            .store(provider.storage())
            .map_err(|error| Error::openmls("store the profile signing key", error))?;
        let identifier = provider
            .rand()
            .random_vec(16)
            .map_err(|error| Error::openmls("generate the profile identifier", error))?;
        Ok(Self { provider, signer, identifier, group: None })
    }

    /// ### Restore a client identity and conversation
    ///
    /// #### Arguments
    ///
    /// * `provider` - Supplies the stored OpenMLS state
    /// * `identifier` - Opaque MLS credential identifier
    /// * `public_key` - Signing key used to find the private key
    /// * `group_id` - Identifier of an existing conversation, if any
    ///
    /// #### Errors
    ///
    /// * [`Error::SigningKeyUnavailable`] if the signing key is missing or unreadable
    /// * [`Error::IncompleteConversation`] if the recorded conversation lacks MLS state
    /// * [`Error::OpenMls`] if loading the group fails
    pub(super) fn load(provider: P, identifier: Vec<u8>, public_key: &[u8], group_id: Option<&[u8]>) -> Result<Self> {
        let signer = SignatureKeyPair::read(provider.storage(), public_key, CIPHERSUITE.signature_algorithm())
            .ok_or(Error::SigningKeyUnavailable)?;
        let group = match group_id {
            Some(id) => Some(
                MlsGroup::load(provider.storage(), &GroupId::from_slice(id))
                    .map_err(|error| Error::openmls("load the conversation", error))?
                    .ok_or(Error::IncompleteConversation)?,
            ),
            None => None,
        };
        Ok(Self { provider, signer, identifier, group })
    }

    /// ### Return the opaque MLS credential identifier
    pub(super) fn identifier(&self) -> &[u8] {
        &self.identifier
    }

    /// ### Build the credential for this identity
    fn credential(&self) -> CredentialWithKey {
        CredentialWithKey {
            credential: BasicCredential::new(self.identifier.clone()).into(),
            signature_key: self.signer.public().into(),
        }
    }

    /// ### Return the active conversation identifier
    pub(super) fn group_id(&self) -> Option<&[u8]> {
        self.group.as_ref().map(|group| group.group_id().as_slice())
    }

    /// ### Delete the active conversation from the provider
    ///
    /// #### Errors
    ///
    /// * [`Error::OpenMls`] if OpenMLS cannot delete the stored group
    pub(super) fn forget_group(&mut self) -> Result<()> {
        if let Some(mut group) = self.group.take() {
            group
                .delete(self.provider.storage())
                .map_err(|error| Error::openmls("remove the stored conversation", error))?;
        }
        Ok(())
    }

    /// ### Return the public signing key
    pub(super) fn contact_key(&self) -> &[u8] {
        self.signer.public()
    }

    /// ### Create a key package and retain its private material
    ///
    /// The recipient must verify the signing key independently.
    ///
    /// #### Arguments
    ///
    /// * `builder` - Key package options, including any signed extensions
    ///
    /// #### Errors
    ///
    /// * [`Error::OpenMls`] if OpenMLS cannot create, store or serialise the package
    pub(super) fn build_key_package(&self, builder: KeyPackageBuilder) -> Result<Vec<u8>> {
        let bundle = builder
            .build(CIPHERSUITE, &self.provider, &self.signer, self.credential())
            .map_err(|error| Error::openmls("create and store the key package", error))?;
        bundle
            .key_package()
            .tls_serialize_detached()
            .map_err(|error| Error::openmls("encode the key package", error))
    }

    /// ### Validate an encoded key package
    ///
    /// #### Arguments
    ///
    /// * `key_package` - TLS-encoded package to check
    ///
    /// #### Errors
    ///
    /// * [`Error::OpenMls`] if decoding or validating the package fails
    /// * [`Error::UnsupportedKeyPackageCipherSuite`] if the package uses a different cipher suite
    pub(super) fn validate_package(&self, key_package: &[u8]) -> Result<KeyPackage> {
        validate_package(self.provider.crypto(), key_package)
    }

    /// ### Create a group and return its Welcome
    ///
    /// #### Arguments
    ///
    /// * `package` - Validated key package whose signing key the caller has verified
    ///
    /// #### Errors
    ///
    /// * [`Error::ConversationAlreadyExists`] if the client already has a group
    /// * [`Error::OpenMls`] if OpenMLS cannot create the group, add the member,
    ///   serialise the Welcome or merge the commit
    pub(super) fn invite_package(&mut self, package: KeyPackage) -> Result<Vec<u8>> {
        if self.group.is_some() {
            return Err(Error::ConversationAlreadyExists);
        }
        let config = MlsGroupCreateConfig::builder()
            .ciphersuite(CIPHERSUITE)
            .use_ratchet_tree_extension(true)
            .build();
        let mut group = MlsGroup::new(&self.provider, &self.signer, &config, self.credential())
            .map_err(|error| Error::openmls("create the conversation", error))?;
        let (_, welcome, _) = group
            .add_members(&self.provider, &self.signer, &[package])
            .map_err(|error| Error::openmls("add the contact to the conversation", error))?;
        let bytes = welcome
            .tls_serialize_detached()
            .map_err(|error| Error::openmls("encode the MLS Welcome", error))?;
        group
            .merge_pending_commit(&self.provider)
            .map_err(|error| Error::openmls("merge the invitation commit", error))?;
        self.group = Some(group);
        Ok(bytes)
    }

    /// ### Join a verified two member conversation
    ///
    /// Staging a Welcome may consume its key package even if a later check fails.
    ///
    /// #### Arguments
    ///
    /// * `welcome` - TLS-encoded MLS Welcome
    /// * `expected_key` - Independently verified signing key of the invitier
    ///
    /// #### Errors
    ///
    /// * [`Error::ConversationAlreadyExists`] if the client already has a group
    /// * [`Error::ExpectedWelcome`] if the decoded message has the wrong type
    /// * [`Error::WelcomeConversationMismatch`] if the members, sender or cipher suite differ
    /// * [`Error::OpenMls`] if decoding, staging, inspecting or storing the Welcome's group fails
    pub(super) fn join(&mut self, welcome: &[u8], expected_key: &[u8]) -> Result<()> {
        self.join_matching(welcome, |key| (key == expected_key).then_some(()).ok_or(Error::WelcomeConversationMismatch))
    }

    /// ### Resolve the verified sender before committing a staged Welcome
    ///
    /// * `welcome` - Incoming MLS Welcome
    /// * `identify` - Match the authenticated sender against expected contact pins
    ///
    /// #### Errors
    ///
    /// * See [`Self::join`]. A failed match must roll back key package consumption.
    pub(super) fn join_matching<T>(&mut self, welcome: &[u8], identify: impl FnOnce(&[u8]) -> Result<T>) -> Result<T> {
        if self.group.is_some() {
            return Err(Error::ConversationAlreadyExists);
        }
        let message = MlsMessageIn::tls_deserialize_exact(welcome)
            .map_err(|error| Error::openmls("decode the MLS Welcome", error))?;
        let MlsMessageBodyIn::Welcome(welcome) = message.extract() else {
            return Err(Error::ExpectedWelcome);
        };
        let config = MlsGroupJoinConfig::builder().use_ratchet_tree_extension(true).build();
        let staged = StagedWelcome::new_from_welcome(&self.provider, &config, welcome, None)
            .map_err(|error| Error::openmls("stage the MLS Welcome", error))?;
        let own_key_matches = staged
            .own_leaf_node()
            .is_some_and(|leaf| leaf.signature_key().as_slice() == self.contact_key());
        if staged.group_context().ciphersuite() != CIPHERSUITE
            || staged.members().count() != 2
            || !own_key_matches
            || staged.welcome_sender_index() == staged.own_leaf_index()
        {
            return Err(Error::WelcomeConversationMismatch);
        }
        let sender = identify(
            staged
                .welcome_sender()
                .map_err(|error| Error::openmls("read the MLS Welcome sender", error))?
                .signature_key()
                .as_slice(),
        )?;
        self.group = Some(
            staged
                .into_group(&self.provider)
                .map_err(|error| Error::openmls("accept the MLS Welcome", error))?,
        );
        Ok(sender)
    }

    /// ### Encrypt text for the active conversation
    ///
    /// #### Arguments
    ///
    /// * `text` - UTF-8 message to encrypt
    ///
    /// #### Errors
    ///
    /// * [`Error::NoActiveConversation`] if the client has no group
    /// * [`Error::OpenMls`] if OpenMLS cannot encrypt, store state or serialise the message
    pub(super) fn encrypt(&mut self, text: &str) -> Result<Vec<u8>> {
        let group = self.group.as_mut().ok_or(Error::NoActiveConversation)?;
        let message = group
            .create_message(&self.provider, &self.signer, text.as_bytes())
            .map_err(|error| Error::openmls("encrypt the message", error))?;
        message
            .tls_serialize_detached()
            .map_err(|error| Error::openmls("encode the encrypted message", error))
    }

    /// ### Authenticate and decrypt a message
    ///
    /// #### Arguments
    ///
    /// * `bytes` - TLS-encoded MLS application message
    ///
    /// #### Errors
    ///
    /// * [`Error::NoActiveConversation`] if the client has no friend group
    /// * [`Error::OpenMls`] if decoding, authentication, decryption or ratchet storage fails
    /// * [`Error::ExpectedApplicationMessage`] if the input is not an encrypted application message
    /// * [`Error::InvalidMessageText`] if the authenticated plaintext is not UTF-8
    pub(super) fn receive(&mut self, bytes: &[u8]) -> Result<String> {
        let group = self.group.as_mut().ok_or(Error::NoActiveConversation)?;
        let message = MlsMessageIn::tls_deserialize_exact(bytes)
            .map_err(|error| Error::openmls("decode the received message", error))?
            .try_into_protocol_message()
            .map_err(|_| Error::ExpectedApplicationMessage)?;
        if message.wire_format() != WireFormat::PrivateMessage || message.content_type() != ContentType::Application {
            return Err(Error::ExpectedApplicationMessage);
        }
        let processed = group
            .process_message(&self.provider, message)
            .map_err(|error| Error::openmls("process the received message", error))?;
        let ProcessedMessageContent::ApplicationMessage(application) = processed.into_content() else {
            return Err(Error::ExpectedApplicationMessage);
        };
        String::from_utf8(application.into_bytes()).map_err(|error| Error::InvalidMessageText(error.utf8_error()))
    }
}
