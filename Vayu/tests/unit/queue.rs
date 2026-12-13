//! Check queue contents and advance the relay clock without sleeping.

use ed25519_dalek::SigningKey;

use crate::relay::MAX_PAYLOAD_BYTES;
use super::*;

/// ### Build a distinct, valid mailbox for a queue fixture
///
/// #### Arguments
///
/// * `seed` - Repeated byte for the test signing key
fn mailbox(seed: u8) -> MailboxAddress {
    let key = SigningKey::from_bytes(&[seed; 32]);
    MailboxAddress::parse(&key.verifying_key().to_bytes()).unwrap()
}

impl Queue {
    /// ### Submit a test payload as a fixed authenticated sender
    ///
    /// #### Arguments
    ///
    /// * `recipient` - Destination under test
    /// * `bytes` - Payload to identify and retain
    /// * `now` - Simulated relay clock
    fn submit(&mut self, recipient: MailboxAddress, bytes: &[u8], now: Instant) -> bool {
        self.try_push(mailbox(250), recipient, MessageId::from_ciphertext(bytes), bytes, now)
    }
}

/// ### Recover encrypted messages in order one nanosecond before expiry
#[cfg(feature = "sqlcipher")]
#[test]
fn preserves_ciphertext_and_destination() -> crate::Result<()> {
    use crate::profile::Profile;

    let root = tempfile::tempdir()?;
    let mut bell = Profile::create(&root.path().join("bell"), "queue fixture")?;
    let mut watson = Profile::create(&root.path().join("watson"), "queue fixture")?;
    bell.verify_contact("Watson", &watson.contact_key()?)?;
    watson.verify_contact("Bell", &bell.contact_key()?)?;
    let welcome = bell.invite("Watson", &watson.key_package()?)?;
    watson.join("Bell", &welcome)?;

    let mut queue = Queue::default();
    let now = Instant::now();
    let first = bell.encrypt("First message")?;
    let second = bell.encrypt("Second message")?;
    let address = watson.mailbox_address();
    assert!(queue.submit(address, &first, now));
    assert!(queue.submit(bell.mailbox_address(), &watson.encrypt("For Bell")?, now));
    assert!(queue.submit(address, &second, now));

    // Use the objective's deadline independently of the relay's retention constant.
    let deadline = now + Duration::from_secs(14 * 86_400);
    let before = deadline - Duration::from_nanos(1);
    let mut waiting = queue.waiting(address, before).into_iter();
    for (expected, text) in [(first, "First message"), (second, "Second message")] {
        let message = waiting.next().unwrap();
        let stored = message.payload_at(before).unwrap();
        assert_eq!(stored, expected);
        assert_eq!(watson.receive(stored)?, text);
        assert!(message.payload_at(deadline).is_none());
    }
    assert!(waiting.next().is_none());
    assert!(queue.waiting(address, deadline).is_empty());
    assert!(queue.messages.is_empty());
    assert_eq!(queue.payload_bytes, 0);
    Ok(())
}

/// ### Expire each copy exactly fourteen days after its own acceptance
#[test]
fn expires_at_the_boundary_even_without_new_submissions() {
    let mut queue = Queue::default();
    let start = Instant::now();
    let deadline = start + Duration::from_secs(14 * 86_400);
    let tick = Duration::from_nanos(1);
    let address = mailbox(1);
    assert!(queue.submit(address, &[1, 2], start));
    assert!(queue.submit(address, &[3], start + tick));
    queue.expire(deadline - tick);
    assert_eq!(queue.messages.len(), 2);
    assert_eq!(queue.payload_bytes, 3);

    queue.expire(deadline);
    assert_eq!(queue.messages.len(), 1);
    assert_eq!(queue.messages[0].bytes, [3]);
    assert_eq!(queue.payload_bytes, 1);
    queue.expire(deadline + tick);
    assert!(queue.messages.is_empty());
    assert_eq!(queue.payload_bytes, 0);
}

/// ### Refuse a full mailbox without evicting its oldest message or blocking others
#[test]
fn mailbox_capacity_is_reclaimed_before_admission() {
    let mut queue = Queue::default();
    let now = Instant::now();
    let address = mailbox(1);
    for index in 0..MAILBOX_LIMIT {
        assert!(queue.submit(address, &[index as u8], now));
    }
    assert!(!queue.submit(address, &[99], now));
    assert_eq!(queue.messages.len(), MAILBOX_LIMIT);
    assert_eq!(queue.messages[0].bytes, [0]);
    assert!(queue.submit(mailbox(2), &[100], now));
    assert!(queue.submit(address, &[101], now + RETENTION));
    assert_eq!(queue.messages.len(), 1);
    assert_eq!(queue.payload_bytes, 1);
}

/// ### Bound both small frames and maximum-sized payloads across many destinations
#[test]
fn relay_limits_apply_across_mailboxes() {
    let now = Instant::now();
    for (size, limit) in [(1, MESSAGE_LIMIT), (MAX_PAYLOAD_BYTES, BYTE_LIMIT / MAX_PAYLOAD_BYTES)] {
        let mut queue = Queue::default();
        for group in 0..limit.div_ceil(MAILBOX_LIMIT) {
            let address = mailbox(group as u8);
            for index in 0..MAILBOX_LIMIT.min(limit - group * MAILBOX_LIMIT) {
                assert!(queue.submit(address, &vec![index as u8; size], now));
            }
        }
        assert!(!queue.submit(mailbox(255), &[1], now));
        assert_eq!(queue.messages.len(), limit);
        assert_eq!(queue.payload_bytes, limit * size);
        assert!(queue.submit(mailbox(255), &[1], now + RETENTION));
        assert_eq!(queue.payload_bytes, 1);
    }
}

/// ### Recheck expiry between writes even if collection began before the deadline
#[test]
fn collection_preserves_the_original_deadline() {
    let mut queue = Queue::default();
    let address = mailbox(1);
    let start = Instant::now();
    let deadline = start + Duration::from_secs(14 * 86_400);
    let before = deadline - Duration::from_nanos(1);
    assert!(queue.submit(address, &[1], start));
    assert!(queue.submit(address, &[2], start + Duration::from_secs(1)));

    let waiting = queue.waiting(address, before);
    assert_eq!(waiting.len(), 2);
    assert_eq!(waiting[0].payload_at(before), Some([1].as_slice()));
    assert!(waiting[0].payload_at(deadline).is_none());
    assert_eq!(waiting[1].payload_at(deadline), Some([2].as_slice()));

    let again = queue.waiting(address, deadline);
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].bytes, [2]);
    assert_eq!(queue.payload_bytes, 1);
}

/// ### Match both the mailbox and message and release the right amount of space
#[test]
fn receipts_remove_only_the_confirmed_copy() {
    let mut queue = Queue::default();
    let now = Instant::now();
    let bell = mailbox(1);
    let watson = mailbox(2);
    let id = MessageId::from_ciphertext(&[1, 2]);
    assert!(queue.submit(bell, &[1, 2], now));
    assert!(queue.submit(watson, &[1, 2], now));
    assert!(queue.submit(watson, &[3], now));
    // A repeat from a different connection cannot redirect the original receipt.
    assert!(!queue.try_push(bell, watson, id, &[1, 2], now));
    assert!(queue.acknowledge(watson, id, now) == Some(mailbox(250)));
    assert!(queue.acknowledge(watson, id, now).is_none());
    assert_eq!(queue.payload_bytes, 3);
    assert_eq!(queue.messages.len(), 2);
    assert_eq!(queue.waiting(bell, now)[0].bytes, [1, 2]);
    assert_eq!(queue.waiting(watson, now)[0].bytes, [3]);
}

/// ### Give a repeated submission the same identity and original expiry
#[test]
fn repeating_ciphertext_does_not_renew_retention() {
    let mut queue = Queue::default();
    let now = Instant::now();
    let owner = mailbox(1);
    let deadline = now + RETENTION;
    assert!(queue.submit(owner, &[42], now));
    assert!(queue.submit(owner, &[42], deadline - Duration::from_secs(1)));
    assert_eq!(queue.payload_bytes, 1);
    assert_eq!(queue.messages.len(), 1);
    assert!(queue.waiting(owner, deadline).is_empty());
    queue.acknowledge(owner, MessageId::from_ciphertext(&[42]), deadline);
    assert_eq!(queue.payload_bytes, 0);
}
