# NEA Project plan

I am building Vayu in Rust for anonymous, delay-tolerant messaging. Every message will be encrypted end to end so the relay cannot read it. Users will provide no name, email address or phone number, and the assessed remote workflow will hide their originating IP addresses from the relay. The relay will temporarily hold encrypted messages for delivery.

The [analysis objectives](/docs/project/analysis/README.md#objectives-and-success-criteria) define what I intend to demonstrate. The [documented design](/docs/project/design/README.md) records choices such as the messaging protocol and storage model.

### Milestone 1: Core encrypted messenger

Demonstrate encrypted text exchange between two local clients, verify contacts and check protected client storage.

- Phase 1: Check an in-memory OpenMLS exchange between two independent clients.
- Phase 2: Add protected client profiles and verified contacts.
- Phase 3: Forward encrypted messages through a local relay.
- Phase 4: Add the command-line workflow and demonstrate the complete exchange.
- Phase 5: Test the milestone against its objectives and record the results.

### Milestone 2: Server-side relay

Run the relay separately and authenticate access to each mailbox.

### Milestone 3: Delay-tolerence

Queue encrypted messages for offline recipients for up to 14 days after relay acceptance. Check retries, duplicates, expiry and delivery status while the relay remains running.

### Milestone 4: Anonymous remote messaging

Check the remote workflow end to end with a recipient who reconnects later. Verify that the relay cannot see the clients’ originating IP addresses and that clients stop rather than connecting directly if the anonymity transport is unavailable.

Milestone 5: Distributed relay network (optional)

Milestone 6: De-reliance on librarys (optional)

Milestone 7: Portable storage (optional)

Milestone 8: Direct peer messaging (optional)

(optional milestone numbers are not in any particular order)
