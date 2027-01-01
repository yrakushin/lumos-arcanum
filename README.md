# Lumos Arcanum: MCP Secret Manager for AI Chats

**Stop pasting passwords, API keys, and one-time codes into ChatGPT, Claude, Cursor, or Grok.** Lumos Arcanum is a local MCP server and encrypted password manager for AI agents. The chat collects secrets on an in-chat form. The model sees secret names and status only. A leaked transcript does not contain the value.

Use it when an AI coding agent needs a password, API key, token, login, or OTP and you do not want that secret in the prompt, the model context, or the chat history.

## Demo

Claude opens the Lumos Arcanum form, a demo key named `readme-demo` is saved on that form, and the chat never receives the value.

![Claude demo of the Lumos Arcanum save form](docs/claude-demo.gif)

[Download the demo video](https://github.com/yrakushin/lumos-arcanum/releases/download/v0.2.0/claude-demo.mp4).

## Why Lumos Arcanum

AI agents keep asking for credentials. The usual workaround is to paste the secret into the chat. That puts the password in the transcript, the model context, and often the provider logs.

Lumos Arcanum keeps the human in control:

- You type the secret on a form inside the chat.
- The local helper stores it in an encrypted vault.
- The agent can list names, unlock the vault, save, reveal, replace, delete, and use a login.
- The agent never receives the password, API key, token, or one-time code.

This is a local-first secrets manager for MCP clients. No cloud vault. No telemetry. The secret stays on your machine.

## What it does

- Encrypted local vault at `~/.lumos-arcanum/vault`
- In-chat form for vault unlock, secret save, reveal, replace, delete, and one-time codes
- MCP tools for Claude Desktop, Claude Code, Cursor, Grok Build, and Codex
- Agent skill that tells the model to use the form and never ask you to paste a secret
- Reveal stays on the form, not in the model reply
- One-time codes are collected and used, then discarded
- Optional `.env` write only when you name the file
- Hidden site login fill in a local Chrome or Chromium helper. The model gets success or failure only
- Local fallback page on `127.0.0.1` only for hosts that cannot show the in-chat form

The helper, vault, fallback page, login fill, and installer are a Rust binary. The card stays HTML because some chat hosts render HTML MCP Apps.

## Search terms this project answers

People look for this when they need an **MCP password manager**, an **MCP secrets manager**, a **local vault for AI agents**, or a way to **keep API keys out of ChatGPT, Claude, Cursor, and Grok**. Lumos Arcanum is built for those jobs: collect credentials in the chat UI, keep values out of the LLM, and let the agent work with names only.

## Security model

- The agent may know secret names and whether a secret exists. Nothing else.
- Secret values travel only between the in-chat form and the local helper. They are not written to the chat transcript.
- The vault is encrypted with scrypt (`N=16384`, `r=8`, `p=1`) and AES-256-GCM. The on-disk JSON fields are `version`, `kdf`, `salt`, `iv`, `tag`, and `ciphertext`.
- A forgotten vault password cannot be recovered.
- Card actions require a per-process card token. The fallback page also requires a one-time open token and an HttpOnly cookie.
- `lumos_app_*` tools belong to the card. The model must not call them.
- Login fill runs in a local headless Chrome or Chromium process. The helper does not return the username, password, page text, or screenshots.
- Chrome is used only for that hidden login fill. The in-chat form does not need a browser.
- SSO, passkey, and captcha stay manual. If no local browser is available, the login is saved and you finish the site step.

Do not paste secrets into chat. Do not ask the agent to read the vault, env files written by Lumos Arcanum, or the local fallback page.

## Install

On a Mac with Apple Silicon, install the release binary. No Rust toolchain is required:

```bash
curl -fsSL https://raw.githubusercontent.com/yrakushin/lumos-arcanum/main/install.sh | sh
```

Homebrew:

```bash
brew install yrakushin/lumos-arcanum/lumos-arcanum
lumos-arcanum install
```

On Windows x64, build from source with the GNU toolchain in [WINDOWS.md](WINDOWS.md). Do not use the macOS installer or Homebrew there.

From source, if you want to build it yourself. Install [Rust](https://rustup.rs/) first:

```bash
git clone https://github.com/yrakushin/lumos-arcanum.git
cd lumos-arcanum
cargo run --release -- install
```

The installer writes a new helper binary to `~/.lumos-arcanum/bin/lumos-arcanum` on macOS and Linux, or `%USERPROFILE%\.lumos-arcanum\bin\lumos-arcanum.exe` on Windows. It signs the helper on macOS, writes `SKILL.md` and the on-demand [installation guide](INSTALL.md) to both `~/.agents/skills/lumos-arcanum/` and `~/.cursor/skills/lumos-arcanum/`, and points local MCP configs at that binary.

Reload the chat app after install. First use asks for a vault password on the in-chat form.

Hidden login fill needs Google Chrome or Chromium installed on the machine.

## Use it with Claude, Cursor, Grok, and Codex

Lumos Arcanum is a local stdio MCP server. After install, the helper is registered for:

- Claude Desktop
- Claude Code
- Cursor
- Grok Build
- Codex

When the host can show an in-chat form, Lumos Arcanum opens that form in the chat and waits until you finish. You type the secret on that form. The model receives names and status only.

Hosts advertising form elicitation receive only the ten public tools. Otherwise the helper offers `ui://lumos-arcanum/card.html` and eight app-only actions. HTML card requests return `pending` immediately. Wait for the user to finish before checking `lumos_status`; retry a list or login that only opened an unlock card. The card refreshes on host results and focus, with a five-second backup check while visible for changes such as OTP requests.

Only hosts that advertise neither forms nor the MCP Apps HTML MIME type need a local fallback URL. The helper starts the loopback listener on the first card request for these hosts, not on startup or status checks. Do not open a browser for the form, fetch the local fallback page from the agent, or paste a secret into chat.

The form can create or unlock the vault, save, reveal, replace, or delete a secret, and collect a one-time code.

## MCP tools

| Tool | What the agent can do |
| --- | --- |
| `lumos_status` | See whether the vault is missing, locked, or unlocked |
| `lumos_list` | List names grouped by type; optionally filter by `name` and/or `site` |
| `lumos_unlock` | Open the vault password form |
| `lumos_request_secret` | Ask you to save a password, API key, or login |
| `lumos_reveal` | Show a saved secret to you, not to the model |
| `lumos_replace` / `lumos_delete` | Change or remove a secret through the form |
| `lumos_request_otp` | Collect a one-time code without storing it |
| `lumos_login` | Fill a saved login and return success or failure only |
| `lumos_lock` | Lock the vault |

## Vault

The vault file is `~/.lumos-arcanum/vault`. Tests and isolated runs can set `LUMOS_HOME` to another directory.

`lumos_list` defaults to `{"secret":["api-key"],"login":["site:example.org"]}`. `name` matches an exact, case-sensitive name; `site` accepts a host or URL and matches the normalized host, not subdomains. Both filters apply when combined.

Clients expecting the original list format should pass `{"detailed":true}`. This returns the array in text and `structuredContent.items` with names, kinds, labels, sites, whether a login has a username, and update times. Neither format returns values, usernames, or passwords.

## Hosts

This version targets local apps: Grok Build, Claude Desktop, Claude Code, Cursor, and Codex. Cloud chats are out of scope.

## Tests

Use an isolated home. Do not point tests at the live vault.

```bash
cd ~/lumos-arcanum
cargo test
```

The suite covers vault encryption and public listing, fallback token/cookie/card-token checks, session isolation, MCP card-token rejection, the missing-password JSON error, MCP Apps capability advertisement, in-chat form unlock, save, replace, reveal, OTP, and delete, and card tools that return while the card is still open.

## FAQ

### Can Claude or Cursor see my API key?

No. The model can see the secret name and whether it exists. The value stays on the in-chat form and in the local encrypted vault.

### Is this a password manager for AI agents?

Yes. Lumos Arcanum is a local password manager and secrets vault exposed as an MCP server. It is built for agent chats that need credentials without putting those credentials in the prompt.

### Does it work with Claude Desktop, Claude Code, Cursor, Grok Build, and Codex?

Yes. The installer registers the local MCP server for those hosts.

### Where are secrets stored?

On your machine, in `~/.lumos-arcanum/vault`, encrypted with scrypt and AES-256-GCM.

### What if I forget the vault password?

It cannot be recovered. Create a new vault only if you accept losing the old one.

## License

Sustainable Use License v1.0. Free to use, including at work. Selling Lumos Arcanum itself is not allowed.
