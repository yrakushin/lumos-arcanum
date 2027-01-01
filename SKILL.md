---
name: lumos-arcanum
description: Use for secrets, passwords, API keys, tokens, one-time codes and site logins. Collect values privately via the Lumos Arcanum form.
---

Use only the public `lumos_*` MCP tools, never `lumos_app_*`. Request only the tool schema needed. If missing, follow [INSTALL.md](INSTALL.md).

Never request values in chat, read or output them. Never read the vault, Lumos-written env files or fallback page. Use only the in-chat form; never open a browser for it. If absent, stop.

Call the requested action directly. Forms wait; `pending` means the card is still open. Don't poll. After user confirmation check `lumos_status` if needed. Retry a blocked list or login after unlock.

Use names and status only. Filter `lumos_list` by name or site when known. Users choose names and must label multiple accounts per site. Only set `envFile` for an explicitly named file.

Use `lumos_request_secret` to save, `lumos_login` to sign in privately. Leave SSO, passkeys and captchas to the user. Without browser support, save the login and let the user finish.
