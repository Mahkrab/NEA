#import "template.typ": *
#heading(level: 1, numbering: none)[References]
#sans([References], weight: "bold", size: 24pt)
#v(4mm)
#let source(n, publisher, title, url) = block(above: 12pt, below: 12pt)[
  #grid(columns: (13mm, 1fr),
    [#label(str(n)) #labelled(n)],
    [#sans(publisher, weight: "bold") #h(3pt) #link(url, text(fill: teal, title))])
]
#sub[Historical background]
#source(1, "Encyclopedia of the Bible", "Atbash · Jeremiah 51:41", "https://www.biblegateway.com/resources/encyclopedia-of-the-bible/Atbash")
#source(2, "Suetonius", "The Life of Julius Caesar · 56", "https://penelope.uchicago.edu/Thayer/E/Roman/Texts/Suetonius/12Caesars/Julius%2A.html#56")
#source(3, "National Cryptologic Museum", "World War 2 · Enigma", "https://www.nsa.gov/History/National-Cryptologic-Museum/Exhibits-Artifacts/Exhibit-View/Article/2719176/world-war-2-enigma/")
#source(4, "GCHQ", "The Pyry Forest Meeting · July 1939", "https://www.gchq.gov.uk/information/the-pyry-forest-meeting")
#source(5, "GCHQ", "Alan Turing and the Polish contribution to work on Enigma", "https://www.gchq.gov.uk/person/alan-turing")
#source(6, "Rivest, Shamir and Adleman", "A Method for Obtaining Digital Signatures and Public-key Cryptosystems · MIT-LCS-TM-082, April 1977", "https://dspace.mit.edu/entities/publication/a2e09fea-6f05-48a5-9ce9-5073dfcde567")
#source(7, "Internet Hall of Fame", "Official biography of Philip Zimmermann", "https://www.internethalloffame.org/official-biography-philip-zimmermann/")
#source(8, "Phil Zimmermann", "Why I Wrote PGP · From the PGP user’s guide", "https://www.philzimmermann.com/EN/essays/WhyIWrotePGP.html")
#sub[Existing services]
#source(9, "Signal Support", "Register a phone number", "https://support.signal.org/hc/en-us/articles/360007318691-Register-a-phone-number")
#source(10, "Signal Support", "What is a safety number and why do I see that it changed?", "https://support.signal.org/hc/en-us/articles/360007060632-What-is-a-safety-number-and-why-do-I-see-that-it-changed")
#source(11, "WhatsApp Help Center", "How to verify your number by SMS", "https://faq.whatsapp.com/424583226816348")
#source(12, "WhatsApp", "Fighting Spyware · Default message encryption", "https://about.fb.com/news/2026/06/fighting-spyware-an-update-from-whatsapp/")
#source(13, "Briar", "Briar User Manual · Adding contacts", "https://briarproject.org/manual/")
#source(14, "Briar", "Briar Mailbox released to improve connectivity", "https://www.briarproject.org/news/2023-briar-mailbox-released/")
#source(15, "Session", "Session lightpaper · Account IDs and message storage", "https://getsession.org/litepaper/pdf")
#source(16, "Session", "Introducing the Session Network Page · Swarms", "https://www.getsession.org/blog/introducing-the-session-network-page")
#source(17, "SecureDrop", "Frequently asked questions · Server memory and encryption", "https://docs.securedrop.org/en/latest/appendices/faq.html")
#source(18, "SecureDrop", "Using the Journalist Workstation · Replies to sources", "https://docs.securedrop.org/en/stable/journalist/workstation.html")
#source(19, "GlobaLeaks", "Reporting · Access codes and follow-up", "https://docs.globaleaks.org/en/stable/reporting/reporting.html")
#pagebreak()
#sans([References continued], weight: "bold", size: 22pt)
#sub[Contact verification and storage]
#source(20, "Briar", "Briar 1.2 · Exchanging contact links", "https://briarproject.org/news/2019-briar-1.2-released-remote-contacts/")
#source(21, "Signal Support", "How do I know if my message was delivered or read?", "https://support.signal.org/hc/en-us/articles/360007320751-How-do-I-know-if-my-message-was-delivered-or-read")
#source(22, "Signal Support", "Disappearing Messages with a Linked Device", "https://support.signal.org/hc/en-us/articles/5532268300186-Disappearing-Messages-with-a-Linked-Device")
#source(23, "Briar", "Quick Start Guide · Accounts and connectivity", "https://briarproject.org/quick-start/")
#source(24, "Briar", "Briar 1.4 · Transfer via SD cards and USB sticks", "https://www.briarproject.org/news/2021-briar-1.4-released/")
#sub[Protocol and storage documentation]
#source(25, "Tor Project", "Set up your onion service · Forwarding to a local port", "https://community.torproject.org/onion-services/setup/")
#source(26, "Tor Project", "Encoding onion addresses · Version and checksum", "https://spec.torproject.org/rend-spec/encoding-onion-addresses.html")
#source(27, "IETF · RFC 1928", "SOCKS Protocol Version 5 · Requests and replies, §§ 4–6", "https://www.rfc-editor.org/rfc/rfc1928.html")
#source(28, "Zetetic", "SQLCipher · Full database encryption for SQLite", "https://www.zetetic.net/sqlcipher/")
#source(29, "IETF · RFC 9420", "The Messaging Layer Security (MLS) Protocol · Key packages and joining a group, §§ 10 and 12", "https://www.rfc-editor.org/rfc/rfc9420.html")

#sub[Project evidence]
The design describes Vayu at revision `de3fcfa`. The source references below start inside the Vayu folder.

#note[*Profile and contact model*  /  `src/profile/store.rs`, `src/profile/mailbox.rs` and `src/profile/conversations.rs`. The query in section 2.2 comes from `pending_for` in `src/profile/delivery.rs`.]

#note[*Relay and delivery*  /  `src/relay/frame.rs`, `login.rs`, `server.rs`, `queue.rs`, `receipt.rs` and `confirmations.rs` in the same directory.]

#note[*Interface*  /  Figure 7 reproduces the terminal cells captured during the three-client workflow in `tests/terminal/screen.rs`. The capture used a separate copy of the test with the application source unchanged.]
