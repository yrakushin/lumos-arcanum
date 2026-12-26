# Lumos Arcanum

Lumos Arcanum lets a local AI chat collect passwords, API keys, logins, and one-time codes on a card. The model sees names and status only. A leaked transcript does not contain the secret.

## What it does

- Encrypted vault at `~/.lumos-arcanum/vault`
- In-chat card with a close button
- Local fallback page on `127.0.0.1` when the host cannot draw the card
- Reveal stays on the card, masked until the eye is clicked, then hides after 15 seconds
- One-time codes are not stored
- Optional `.env` write only when the user names the file

## Install

```bash
cd ~/lumos-arcanum
npm install
node scripts/install.mjs
```

Reload the chat app after install. First use asks for a vault password on the card. A forgotten vault password cannot be recovered.

## Hosts

First version targets local apps: Grok Build, Claude Desktop, Claude Code, and Codex. Cloud chats are out of scope.

## License

Sustainable Use License v1.0. Free to use, including at work. Selling Lumos Arcanum itself is not allowed.
