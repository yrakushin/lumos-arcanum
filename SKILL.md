---
name: lumos-arcanum
description: Collects passwords, API keys, logins, and one-time codes through the Lumos Arcanum card so the model never sees the value. Use when the user needs to save, reveal, replace, delete, or use a secret, password, API key, token, login, or one-time code, or when a site login is required.
---

# Lumos Arcanum

Use this skill whenever a password, API key, token, login, or one-time code is needed.

## Hard rules

- Never ask the user to paste a secret, password, code, or key into the chat.
- Never read `~/.lumos-arcanum/vault`, env files written by Lumos Arcanum, or the local fallback page.
- Never print, echo, or summarize a secret value.
- The agent may know secret names and whether a secret exists. Nothing else.
- The secret form opens in the chat. Do not open a browser, a Browser pane, or any other page for it.
- If the in-chat form does not appear, stop. Do not fall back to chat paste.

## Tools

Call the `lumos-arcanum` MCP tools. Never call `lumos_app_*` tools. Those belong to the card.

Card tools open the form in the chat and wait until the user finishes or cancels. Then check `lumos_status` if you need the vault state. Do not open a browser or any page for the form.

- `lumos_status` — vault missing, locked, or unlocked
- `lumos_list` — secret names only
- `lumos_unlock` — vault password card
- `lumos_request_secret` — save a secret or login
- `lumos_reveal` — user-only reveal card
- `lumos_replace` / `lumos_delete` — change or remove through the card
- `lumos_request_otp` — one-time code, not stored
- `lumos_login` — fill a saved login; result is success or failure only
- `lumos_lock` — lock the vault

The user names secrets. For several accounts on one site, require an account label.

Write a value to a `.env` file only when the user explicitly names that file.

## Login

Use a saved login without showing it. SSO, passkey, and captcha stay manual. If no browser helper is available, save the login and let the user finish.

## Install

If the tools are missing, clone `https://github.com/yrakushin/lumos-arcanum.git`, run `cargo run --release -- install` from that directory, and ask the user to reload MCP.
