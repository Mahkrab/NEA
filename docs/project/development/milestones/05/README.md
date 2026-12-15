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
