# Install Lumos Arcanum

Only install if the MCP tools are missing. Reload the chat app after installation.

On macOS Apple Silicon, install the release binary:

```bash
curl -fsSL https://raw.githubusercontent.com/yrakushin/lumos-arcanum/main/install.sh | sh
```

On Windows, do not use the macOS installer. Follow [WINDOWS.md](https://github.com/yrakushin/lumos-arcanum/blob/main/WINDOWS.md): build the x64 GNU release binary, then run `lumos-arcanum.exe install`. The helper is `%USERPROFILE%\.lumos-arcanum\bin\lumos-arcanum.exe`. Codex reads `%CODEX_HOME%\config.toml` when `CODEX_HOME` is set, otherwise `%USERPROFILE%\.codex\config.toml`.

On other systems, clone `https://github.com/yrakushin/lumos-arcanum.git` and run `cargo run --release -- install` from that directory.
