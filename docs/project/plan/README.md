# NEA Project plan

### Milestone 1: Core encrypted messenger

Demonstrate encrypted text exchange between two local clients, verify contacts and check protected client storage.

- Phase 1: Check an in-memory OpenMLS exchange between two independent clients.
- Phase 2: Add protected client profiles and verified contacts.
- Phase 3: Forward encrypted messages through a local relay.
- Phase 4: Add the command-line workflow and demonstrate the complete exchange.
- Phase 5: Test the milestone against its objectives and record the results.

### Milestone 2: Server-side relay

Run the relay separately and authenticate access to each mailbox.

- Phase 1: Run the relay as a separate service.
- Phase 2: Establish mailbox identifiers and ownership.
- Phase 3: Authenticate access and reject unauthorised clients.
- Phase 4: Connect clients to the service and test the workflow.

### Milestone 3: Delay-tolerence

Queue encrypted messages for offline recipients for up to 14 days after relay acceptance. Check retries, duplicates, expiry and delivery status while the relay remains running.

- Phase 1: Queue encrypted messages for offline recipients.
- Phase 2: Collect queued messages after reconnecting.
- Phase 3: Handle acknowledgements, retries and duplicates.
- Phase 4: Enforce the 14-day expiry and test delivery states.

### Milestone 4: Anonymous remote messaging

Check the remote workflow end to end with a recipient who reconnects later. Verify that the relay cannot see the clients’ originating IP addresses and that clients stop rather than connecting directly if the anonymity transport is unavailable.

- Phase 1: Configure an onion service for the relay.
- Phase 2: Connect clients through Tor without direct fallback.
- Phase 3: Check what the relay can observe.
- Phase 4: Test delayed delivery across separate networks.

### Milestone 5: Distributed relay network (optional)

Explore whether messages can be made available through more than one relay.

- Phase 1: Assess a suitable distribution approach.
- Phase 2: Prototype relay coordination.
- Phase 3: Test delivery and failure handling.
- Phase 4: Evaluate the privacy and complexity trade-offs.

### Milestone 6: De-reliance on librarys (optional)

Explore a smaller reliance on libraries without replacing established cryptography with my own.

- Phase 1: Identify a suitable non-cryptographic component.
- Phase 2: Design a replacement.
- Phase 3: Implement and compare it with the existing component.
- Phase 4: Test and evaluate the trade-offs.

### Milestone 7: Portable storage (optional)

Investigate running Vayu with its profile on removable storage.

- Phase 1: Identify files written during use.
- Phase 2: Support an external profile location.
- Phase 3: Check temporary files, logs and operating system writes.
- Phase 4: Test portability and document remaining traces.

### Milestone 8: Direct peer messaging (optional)

Explore direct delivery between connected clients.

- Phase 1: Assess the privacy and connection requirements.
- Phase 2: Prototype direct connections.
- Phase 3: Exchange encrypted messages between peers.
- Phase 4: Test availability and compare with relay delivery.

(optional milestone numbers are not in any particular order)
