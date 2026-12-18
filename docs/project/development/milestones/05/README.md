# Milestone 5 development

## Phase 1: a full-screen chat

I used to get a new prompt every time a message arrived, even if I was halfway through typing. I gave the [message editor](/Vayu/src/cli/session/ui/editor.rs) its own space at the bottom of the screen. Now a receipt changes the status beside the message I sent and leaves the cursor where I put it.

I kept the [same session](/Vayu/src/cli/session.rs) behind both interfaces. I can still type `/share`, click Share invite or press `Ctrl+S`. All three ask Vayu to generate an invitation in the same way. I use `--plain` if I want the old prompts.

| What I want to do | Keys |
| --- | --- |
| Open Actions and choose an item | Ctrl+K, arrows, Enter |
| Share my invitation | Ctrl+S |
| Request a copy of the invitation or fingerprint | Ctrl+Y or Ctrl+F in the invitation window |
| Add a contact | Ctrl+N |
| Start the chat once we've both verified each other | Ctrl+G |
| Retry pending messages | Ctrl+R |
| Open help or close a panel | Ctrl+P or Esc |
| Quit | Ctrl+Q |

Copying depends on the terminal allowing clipboard requests. Vayu only makes one when I choose to copy something.

In my [terminal tests](/Vayu/tests/terminal/screen.rs) I left the cursor just before the exclamation mark in “Café !”. Watson sent “Still typing?”. I added ☕ and clicked Send. Watson received “Café ☕!” and Bell saw the confirmation beside the message.

I also started a chat with two fresh profiles using the shortcuts. With Watson offline, Bell saw “Queued”. When Watson came back, the same message changed to “Confirmed”. I still need to make it easier to find a contact and switch between chats.

## Phase 2: adding a contact

I can open my [contact list](/Vayu/src/cli/session/ui/view/contacts.rs) with `Ctrl+L` or by clicking Contacts. I can see who I've verified, which chat is open and whether I need to check a key again.

We both share our invitations with `Ctrl+S`. I press `Ctrl+N`, give the contact a name and paste their invitation. Vayu then asks me for the fingerprint I got from them separately. Once we've both checked each other, one of us presses `Ctrl+G` to start the chat.

I ran into a problem copying invitations in tmux. The terminal could ignore the clipboard request and Vayu was using the mouse for its own buttons. I now use the Windows clipboard directly on WSL. If copying fails, I can press `Ctrl+T` in the invitation window and select the text myself. In tmux I hold Shift while dragging. Esc takes me back.

In my [terminal test](/Vayu/tests/terminal/screen.rs) I typed “Only for Watson”, saved Holmes and clicked his name. I pressed Esc at the invitation prompt. My draft was still there and Watson received it when I pressed Enter. I also tried a different key under Watson's name. Cancelling left “Check key” beside his name.

I can now save several contacts, but I still have one chat per profile. I'll tackle switching between chats next.

## Phase 3: switching chats

I could save Holmes alongside Watson, but I still had to remove my chat with Watson before I could talk to Holmes. I can now click either name in the sidebar or use `Ctrl+L`, the arrow keys and Enter.

The awkward part was a [database trigger](/Vayu/src/profile/store.rs) I'd used to clear old messages when I reset a chat. It ran whenever the group changed, so switching chats would have emptied my outbox. I gave each pending message and received identifier a chat and now only clear those records when I remove that chat.

I [upgraded a version 4 profile](/Vayu/tests/unit/route.rs) with a message waiting for Watson, started a chat with Holmes and reset it. Watson's message still had exactly the same encrypted bytes. Vayu also recognised a message I'd already received before the upgrade.

In my [three-client test](/Vayu/tests/terminal/screen.rs) Watson came back online while I was talking to Holmes. When I switched back to Watson I saw his reply and the confirmation beside my original message. I also [restarted Bell](/Vayu/tests/terminal/resume.rs) with Holmes selected and a message waiting for Watson. The retry went to Watson and my next message went to Holmes.

I still have to send or clear my draft before I switch. Next I'll keep a separate draft and scroll position for each chat and show which chats have unread messages.

## Phase 4: keeping my place

I used to have to finish a message before I could look at another chat. Now I can leave a draft in each one. I can also press `Ctrl+L` and type part of a name to find someone. I made the recipient stand out just above the message I'm editing.

In my [terminal test](/Vayu/tests/terminal/screen.rs) I typed “Only for Watson” and used `Ctrl+Left` to move back a word. I switched to Holmes, started a different draft and searched for “WAT”. When I got back I typed “Dr ” and it went straight in front of Watson. I used `Ctrl+Right` and `Ctrl+W` to replace the last word. Watson received “Only for Dr Watson!” and Holmes's draft was still there.

I also scrolled back through nine messages from Watson and switched to Holmes. Watson sent a long reply. When I switched back I could still see the same lines, with one new message waiting below. I pressed Esc to see it and the unread count cleared.

## Phase 5: trying the whole workflow

I tried typing my first message before I started the chat. Ctrl+G told me to finish or clear the draft, but I couldn't send it until I'd started the chat. I'd accidentally made deleting my message the easiest way out.

I changed the [message box](/Vayu/src/cli/session/ui/view.rs) to show Start until the chat is ready. I repeated the test with “Waiting for Watson”. This time Ctrl+G started the chat and left the message for me to send. I also added a hint about switching contacts and a short explanation beside Queued and Confirmed.

## Milestone 5 sign-off

I can now switch between Watson and Holmes without losing my place or sending a draft to the wrong person. In my [terminal tests](/docs/project/testing/README.md#milestone-5-using-the-terminal), Holmes received “Green folder” and Watson collected “Blue notebook” after reconnecting. I saw the status change from Queued to Confirmed. That covers the behaviour I set out to check in O14.
