# Build and install Lumos Arcanum on Windows

Lumos Arcanum builds from the existing Rust sources on x64 Windows. The steps below use Rust's GNU toolchain and w64devkit, then run the installer. Git and PowerShell are required. The build tools are stored under `%LOCALAPPDATA%`, and the `PATH` changes apply to the current PowerShell session.

Do not use the macOS `install.sh` script or Homebrew on Windows.

## 1. Clone the repository and prepare Rust

Run the following blocks in the same PowerShell session.

```powershell
$ErrorActionPreference = 'Stop'
git clone https://github.com/yrakushin/lumos-arcanum.git
if ($LASTEXITCODE -ne 0) { throw 'git clone failed' }
Set-Location -LiteralPath 'lumos-arcanum'

$buildRoot = Join-Path $env:LOCALAPPDATA 'LumosArcanum\build-gnu-x64'
New-Item -ItemType Directory -Force -Path $buildRoot | Out-Null
$env:RUSTUP_HOME = Join-Path $buildRoot 'rustup'
$env:CARGO_HOME = Join-Path $buildRoot 'cargo'
$env:CARGO_TARGET_DIR = Join-Path $buildRoot 'target'

$rustupUrl = 'https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-gnu/rustup-init.exe'
$rustupInstaller = Join-Path $buildRoot 'rustup-init.exe'
Invoke-WebRequest -UseBasicParsing -Uri $rustupUrl -OutFile $rustupInstaller
$rustupChecksum = (Invoke-RestMethod -Uri "${rustupUrl}.sha256").Trim().Split(' ')[0]
if ((Get-FileHash -LiteralPath $rustupInstaller -Algorithm SHA256).Hash -ne $rustupChecksum) {
    throw 'rustup checksum mismatch'
}

& $rustupInstaller -y --no-modify-path --default-host x86_64-pc-windows-gnu --default-toolchain stable --profile minimal
if ($LASTEXITCODE -ne 0) { throw 'Rust installation failed' }
```

The host option explicitly selects `x86_64-pc-windows-gnu`. [Rustup on Windows](https://rust-lang.github.io/rustup/installation/windows.html)

## 2. Add the GNU assembler and build

Use the `dlltool.exe` and assembler from w64devkit. Use the `x86_64-w64-mingw32-gcc.exe` shipped with Rust as the linker driver so that it picks up Rust's bundled MinGW libraries.

```powershell
$kitName = 'w64devkit-x64-2.12.1.7z.exe'
$kitArchive = Join-Path $buildRoot $kitName
$kitUrl = "https://github.com/skeeto/w64devkit/releases/download/v2.12.1/$kitName"
$kitChecksum = '4b83a2d99084cd47a63d7845cfcf6cb21423a2b941ef59f7b17d152d82e3333a'
Invoke-WebRequest -UseBasicParsing -Uri $kitUrl -OutFile $kitArchive
if ((Get-FileHash -LiteralPath $kitArchive -Algorithm SHA256).Hash -ne $kitChecksum) {
    throw 'w64devkit checksum mismatch'
}

$extract = Start-Process -FilePath $kitArchive -ArgumentList '-y' `
    -WorkingDirectory $buildRoot -WindowStyle Hidden -Wait -PassThru
if ($extract.ExitCode -ne 0) { throw 'w64devkit extraction failed' }

$cargoBin = Join-Path $env:CARGO_HOME 'bin'
$kitBin = Join-Path $buildRoot 'w64devkit\bin'
$sysroot = Join-Path $env:RUSTUP_HOME 'toolchains\stable-x86_64-pc-windows-gnu'
$rustMinGW = Join-Path $sysroot 'lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained'
$env:PATH = "$cargoBin;$kitBin;$rustMinGW;$env:PATH"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = Join-Path $rustMinGW 'x86_64-w64-mingw32-gcc.exe'

cargo build --release --locked --jobs 4
if ($LASTEXITCODE -ne 0) { throw 'Lumos Arcanum build failed' }
$builtServer = Join-Path $env:CARGO_TARGET_DIR 'release\lumos-arcanum.exe'
Get-Item -LiteralPath $builtServer
```

A clean release build can take several minutes, including the final optimization pass. [w64devkit 2.12.1 release](https://github.com/skeeto/w64devkit/releases/tag/v2.12.1)

## 3. Install

Close Codex and the other chat apps before replacing an executable they are using. Then run the installer from the built binary:

```powershell
& $builtServer install
```

The installer copies the helper to `%USERPROFILE%\.lumos-arcanum\bin\lumos-arcanum.exe`, writes the skill to `%USERPROFILE%\.agents\skills\lumos-arcanum\SKILL.md` and `%USERPROFILE%\.cursor\skills\lumos-arcanum\SKILL.md`, and registers the MCP server for Cursor, Codex, Grok, Claude Code, and Claude Desktop when those apps are present.

Codex reads `%CODEX_HOME%\config.toml` when `CODEX_HOME` is set, otherwise `%USERPROFILE%\.codex\config.toml`. If you need to register Codex by hand, add this table and replace the path with the installed helper:

```toml
[mcp_servers.lumos-arcanum]
command = 'C:\Users\<username>\.lumos-arcanum\bin\lumos-arcanum.exe'
args = []
startup_timeout_sec = 30
tool_timeout_sec = 700
```

Use the actual profile path if it is stored elsewhere. Single quotes preserve the Windows path separators in TOML. [Codex MCP configuration](https://learn.chatgpt.com/docs/extend/mcp?surface=cli#connect-codex-to-an-mcp-server)

## 4. Verify the server and the in-chat form

1. Restart Codex after install. If the CLI is installed, `codex mcp get lumos-arcanum` shows the enabled server and its command.
2. In a Codex chat, invoke `$lumos-arcanum` and ask it to call `lumos_status`. A fresh installation can report that the vault is missing.
3. Ask the skill to open an OTP form with `lumos_request_otp`. Cancel from the form to check that it renders. To test submission on a fresh instance, enter a dummy value in the form and use `lumos_lock` afterward to clear it from server memory. If the form is missing from the chat, stop the test.

The Windows x64 check used Rust GNU, w64devkit 2.12.1, and Codex desktop. It covered a release build from source, MCP tool and resource discovery, `lumos_status`, and OTP form submission in chat.

## Troubleshooting

| Symptom | Fix |
| --- | --- |
| `error calling dlltool 'dlltool.exe': program not found` | Prepend `w64devkit\bin` to the build session's `PATH`. |
| `dlltool.exe: CreateProcess` while generating an import library | Put `w64devkit\bin` before Rust's `self-contained` directory on `PATH` so the DLL tool can use its assembler. |
| `cannot find -lgcc_eh` when linking with w64devkit's `gcc.exe` | Set `CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER` to Rust's bundled `x86_64-w64-mingw32-gcc.exe`, as in step 2. |
| `codex mcp get` shows an enabled server, but the chat cannot call it | Restart the Codex app and invoke the skill again. |
