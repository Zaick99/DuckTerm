<div align="center">

<img src="assets/readme/hero.svg" width="100%" alt="DuckTerm, a fast SSH client and terminal for Windows, macOS, Linux, Android and iOS">

# DuckTerm: SSH client and terminal for Windows, macOS, Linux, Android and iOS

**A free, open source SSH, Telnet, SFTP and serial terminal written in Rust.**<br>
As simple as PuTTY, with tabs, split panes, one command on many servers and a post-quantum vault.

<a href="https://github.com/Zaick99/DuckTerm/releases/latest"><img src="assets/readme/badge-release.svg" height="28" alt="Release 0.3.14"></a>
<a href="LICENSE"><img src="assets/readme/badge-license.svg" height="28" alt="MIT license"></a>

<a href="#download"><img src="assets/readme/badge-download.svg" height="28" alt="Download"></a>
<a href="docs/guide.md"><img src="assets/readme/badge-guide.svg" height="28" alt="Guide"></a>
<a href="CHANGELOG.md"><img src="assets/readme/badge-changelog.svg" height="28" alt="Changelog"></a>

<br>

<img src="assets/readme/card-groups.svg" width="49%" alt="One command, everywhere: group your servers and switches and type once; only the ones with something to say answer">
<img src="assets/readme/card-drag.svg" width="49%" alt="Everything by dragging: split, move, enlarge and regroup terminal tabs with no shortcuts to learn">
<img src="assets/readme/card-vault.svg" width="49%" alt="Post-quantum vault: connections and passwords sealed with ML-KEM-1024 and X25519 behind one password">
<img src="assets/readme/card-files.svg" width="49%" alt="Files both ways: paste a file to upload it over SFTP, pull a name out of ls to download it">
<img src="assets/readme/card-restore.svg" width="49%" alt="Right where you left it: tabs come back connected with their text, dropped SSH sessions reconnect by themselves">
<img src="assets/readme/card-fast.svg" width="49%" alt="Small and fast: one native Rust executable, no web engine, over 700 tab icons, automatic updates">

<img src="assets/readme/pond.svg" width="100%" alt="">

## Your agent, on your servers

<img src="assets/readme/agent.png" width="828" alt="An AI agent working in DuckTerm: Claude Code on the left finds why a shop is slow, while its commands run in plain sight in the open SSH sessions of web-01, web-02 and db-01">

<sub>Drop <b>Claude Code</b>, <b>Codex</b> or <b>Hermes</b> on a group: it works in the SSH sessions you already have open, and every command it runs stays there to be read.</sub>

<br>

## Files, beside the shell

<img src="assets/readme/files.png" width="828" alt="The SFTP file manager of DuckTerm: three local files dragged into a folder of the server web-01, with the preview of an nginx configuration">

<sub>Tabs, two panels, preview and search. Drag from this computer to a server, or from one server to another.</sub>

<br>

## One terminal, five systems

<img src="assets/readme/linux.png" width="828" alt="DuckTerm on Linux: ten switches in one window and, below, one shell that commands them all and lists only the errors, with the name of each machine">

<sub><b>Linux</b>: ten switches, one prompt, only the errors.</sub>

<br>

<img src="assets/readme/windows.png" width="410" alt="DuckTerm on Windows: cmd, PowerShell, groups and saved SSH and Telnet connections on one page">
<img src="assets/readme/macos.png" width="410" alt="DuckTerm on macOS: a local shell with file icons beside a Cisco switch, in split panes, and the shell they share below">

<sub><b>Windows</b>: every connection one click away. &nbsp;·&nbsp; <b>macOS</b>: split panes, side by side.</sub>

<br>

<img src="assets/readme/ios.png" width="828" alt="DuckTerm on iPhone: the locked vault, the saved SSH connections, and the console of a switch">

<sub><b>iPhone and iPad</b>: the same vault, the same consoles.</sub>

<br>

<img src="assets/readme/android.png" width="828" alt="DuckTerm on Android: the locked vault, the saved SSH connections, and a console with its own row of Esc, Tab, Ctrl and arrow keys">

<sub><b>Android</b>: your servers in your pocket, with Esc, Ctrl and arrows.</sub>

<img src="assets/readme/pond.svg" width="100%" alt="">

</div>

## Download

| System | File from the [latest release](https://github.com/Zaick99/DuckTerm/releases/latest) |
|---|---|
| **Windows** 10, 11 | `DuckTerm-Setup.exe` installs it, with no administrator password; `DuckTerm.exe` is portable. `-arm64` for ARM |
| **macOS** 11+ | `.dmg`, Apple silicon and Intel |
| **Linux** | `.deb` for Debian and Ubuntu, `.tar.gz` for the others; x86_64 and ARM64 |
| **Android** 8+ | `.apk` |
| **iPhone, iPad** iOS 15+ | `.ipa`, unsigned: install it with AltStore or Sideloadly and your own Apple ID |

There is no commercial certificate, so Windows and macOS warn on the first run. Check the file against `SHA256SUMS.txt`.
It updates itself, except on phones. On Android, for now, a new version installs only after removing the old one, **which deletes its vault**.

## What it does

- **SSH** with passwords, keys, agent, jump hosts, proxies and X11, and post-quantum key exchange where the server has it. **Tunnels** open and close while you work.
- **Telnet, raw TCP and serial** consoles for switches, routers and everything older than you.
- **Cluster commands**: run `apt update` or `show mac address-table` on a whole group and read who answered what, or only where the answers differ.
- **AI agents in a group**: drop Claude Code or Codex on it and they work on its consoles, with your permission and in plain sight.
- **A file explorer** beside every shell, local ones included: tabs, two panels, preview, search, rename many at once; drag files
  in, out, or from one server to another over SFTP.
- **Readable output**: IP addresses, interfaces and errors coloured on any device, with nothing to install there.
- **Import** from OpenSSH, PuTTY and Tabby, and the whole configuration in **one encrypted file**. **Six languages**, light and dark.

The details of each are in the [guide](docs/guide.md).

## Questions

**Is it an alternative to PuTTY, MobaXterm, Termius or Tabby?** Yes, for SSH, Telnet, serial and SFTP. It has no Zmodem
and no plugins.

**Is it free?** Yes, under the MIT license, with no account and no telemetry. Once a day it asks GitHub for a newer version, and
you can turn that off.

**What does post-quantum mean here?** The vault is sealed with ML-KEM-1024 together with X25519: whoever copies the vault file
alone cannot open it, today or with a quantum computer. Whoever copies the key file too is stopped only by your password, so
choose a long one: there is no recovery. [More](docs/guide.md#encryption).

## Building

Stable Rust, plus `libudev-dev` on Linux.

```bash
cargo build --release
```

Packages: `packaging/linux/build.sh`, `packaging/macos/build.sh`, `packaging/ios/build.sh` and `android/build.sh`.

## License

[MIT](LICENSE). Inspired by [Tabby](https://github.com/Eugeny/tabby). Brands and icons belong to their owners:
[third-party notices](THIRD-PARTY-NOTICES.md).

<div align="center">

<sub>Every picture is the real app; the servers and switches in it are simulated. The agent's words are scripted, its commands really ran in those sessions. Windows ran under Wine, iOS and Android in their simulators.</sub>

<br><br>

<a href="https://github.com/Zaick99/DuckTerm"><img src="assets/readme/finale.svg" width="100%" alt="Take the duck home. If it saved you ten windows, leave it a star."></a>

</div>
