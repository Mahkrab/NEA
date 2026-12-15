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
