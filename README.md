<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo-light.png">
  <img src="assets/logo.png" alt="DuckTerm" width="420">
</picture>

**A fast terminal for SSH, Telnet, serial and local shells, with every connection in a post-quantum vault.**
Drag a tab to split the window, group machines and run one command on all of
them: only the ones that have something to say answer.
For Windows, macOS, Linux and Android.

[![Latest release](https://img.shields.io/github/v/release/Zaick99/DuckTerm?style=flat-square&label=release&color=f5a524)](https://github.com/Zaick99/DuckTerm/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Zaick99/DuckTerm/total?style=flat-square&label=downloads&color=2ea043)](https://github.com/Zaick99/DuckTerm/releases)
![Platforms](https://img.shields.io/badge/Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20Android-0078d4?style=flat-square)
![Rust](https://img.shields.io/badge/Rust-2024-b7410e?style=flat-square)
[![License](https://img.shields.io/badge/license-MIT-57606a?style=flat-square)](LICENSE)

[**Download**](https://github.com/Zaick99/DuckTerm/releases/latest) ·
[Dragging](#everything-by-dragging) ·
[Files](#files) ·
[Groups](#groups) ·
[Console](#the-console) ·
[Connections](#connections) ·
[Encryption](#encryption) ·
[Building](#building) ·
[Changelog](CHANGELOG.md)

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/shell-dark.png">
  <img src="assets/readme/shell-light.png" alt="A local shell: one thin bar with the tab, the **+** and the settings, the folder in small above an orange prompt, and the files listed with their icons" width="900">
</picture>

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/panes-dark.png">
  <img src="assets/readme/panes-light.png" alt="Ten simulated switches in one window, four, three and three, with the common shell of the group below: the filter Errors lists the error lines of all of them, each with the name of its machine, and the prompt stands at the bottom" width="900">
</picture>

</div>

> The interface speaks English, Italian, Spanish, French, German and Portuguese. It starts in the
> language of the system, and **Settings › Appearance › Language** changes it at once. The
> pictures are real screenshots, taken on simulated switches.

DuckTerm starts from the ideas of [Tabby](https://github.com/Eugeny/tabby),
rewritten from scratch in Rust with the simplicity of PuTTY: one executable, one
window, no web engine inside.

---

## Download

| File | What it is |
|---|---|
| [`DuckTerm.exe`](https://github.com/Zaick99/DuckTerm/releases/latest) | Windows 10 or 11, 64-bit; portable, nothing to install |
| `DuckTerm-arm64.exe` | the same, for Windows on ARM |
| `DuckTerm-<version>-macos.dmg` | macOS 11 or later, Apple silicon and Intel |
| `DuckTerm-<version>-linux-amd64.deb`, `-arm64.deb` | Debian, Ubuntu and derivatives |
| `DuckTerm-<version>-linux-*.tar.gz` | any other Linux with X11 or Wayland |
| `DuckTerm-<version>-android.apk` | Android 8 or later |

Nothing is signed with a commercial certificate: SmartScreen and Gatekeeper warn on
the first run. The SHA-256 of every file is in `SHA256SUMS.txt`, next to the downloads.

**It updates itself.** Once a day DuckTerm asks GitHub whether there is a newer version; it sends nothing
about you or your connections. The new one is downloaded, its SHA-256 checked, and it takes the place of
the old one when you close the window, or at once with **Update**. A session is never closed for an
update. The `.deb` asks for the administrator password; on Android the button opens the download page.
**Automatic updates**, in the settings, turns it off.

---

## Everything by dragging

**No key combination to learn.** Take a tab, or the title of a pane, and put it where
you want it. The panes slide into the new arrangement while you are still dragging, contents
included, and the tabs open a gap: what you see is what you get when you let go.

| Drag | Onto | What happens |
|---|---|---|
| a tab | another place in the bar | the tabs change order |
| a tab | the side of a terminal | the window splits on that side, as many times as you like |
| the title of a pane | another pane | it moves to that side; on the centre, the two swap |
| the title of a pane | the edge of the window | it takes the whole side |
| the title of a pane | the bar | it becomes a tab again |
| a line between two panes | anywhere | one grows, the other shrinks; it stops by itself halfway or in line with the others; a double click makes them equal |
| a tab or a pane | the line between two panes | in the middle it goes between them, near the top above both, near the bottom below both |
| a tab or a pane | the tab of a group | it goes inside, just for now; what is saved does not change |
| a saved connection | a pane, the bar | it opens there; onto another group of the list, in the settings, it changes group |

When the tabs are too many only their icons stay; the one under the pointer shows its name.
Holding a tab over another one for half a second opens that one, to drop it inside.
**Esc** leaves everything as it was. A double click on the title of a pane, or its right click, enlarges it to the whole
window and back. The empty part of the bar moves the window. On a phone, sliding along the bar scrolls it: pull the tab down to move it.

---

## Files

**Every SSH session also moves files**, over the same connection, with nothing to configure.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/files-dark.png">
  <img src="assets/readme/files-light.png" alt="An SSH session after pasting a file and a folder: a strip at the top says two items were uploaded, and the files of the machine are listed next to the terminal" width="900">
</picture>

| Do this | What happens |
|---|---|
| paste or drop files on an SSH session | they are uploaded to the folder the shell is in, folders included |
| do it on the common shell of a group | they go to every machine of the group that is connected over SSH |
| press on a name printed by `ls` and pull it out of the window | a copy lands on your desktop |
| select several names first, then pull the selection | all of them, in one go |
| pull it onto another pane | from one machine to the other, or into the folder of a local shell |
| drop files on a local shell | their paths are typed, quoted |

- **The folder icon** next to the wheel opens the files of the machine beside the terminal. Click a folder to enter, double
  click a file to download it, right click to rename or delete. Dragging a file onto a folder moves it.
- **Names in the text are checked** against the folder that was listed, so ordinary words are never taken for files. Inside
  the terminal, dragging selects as always.
- **It is a copy**: the original stays on the server. A file takes its place only when it is complete, and an existing one
  is replaced only if you say so.
- Files pulled out always go to the desktop, whichever folder is under the pointer; **Download** uses the downloads folder. With
  Wayland the system may not tell where files dropped from other programs land: they go to the active pane.
- It needs SFTP on the other side. Not on Android.

---

## Groups

**One command, every machine, only the useful answers.** Give the same **Group** to several
connections, click it in the page of the **+** and type in the common shell. The command runs in the real
session of each machine, and **Matches** shows only the ones that found
something: `show mac address-table address 0011.22aa.bbcc` answers with the one switch that
has it, `find / -name app.conf` with the servers that have the file.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/group-dark.png">
  <img src="assets/readme/group-light.png" alt="The common shell of a group of ten machines as one console: every line starts with the name of the machine that wrote it, and addresses, interfaces and errors are coloured" width="900">
</picture>

- **All the consoles at once.** Opening a group lays its machines out in a grid, ten of them as
  4 + 3 + 3, with the common shell below; the text shrinks to keep 80 columns. **Tabs** gives
  each console its own tab back, **Grid** gathers them again.
- **Every line says who wrote it.** The answers are one plain console, with the name of the machine
  in front; a click on the name goes to its session.
- **Add just for now**, in the right click on the tab of a group, lends it a connection of another group
  until you close it; what is saved does not change. Dropping a tab on it does the same.
- **A connection turned off**, with its switch in **Settings › Connections**, stays out of the group without
  being deleted.
- **Reopen** lists the consoles of the group you closed: a click brings one back with the others.
- **Long lines wrap**, with the name of the machine on the first row.
- **`clear`** empties the common console, **`clear all`** the ones of the machines too.
- **Errors** collects the error lines of every machine in one list, Cisco messages of severity
  0 to 3 included.
- **It waits for the prompt**, so a long `apt update` shows its state machine by machine, and ends
  as done or **with errors** when the output says so.
- **Pagers go on by themselves** (`--More--`), and a question such as the `sudo` password is
  answered once for everybody.
- **Commands that can do damage ask first**: `reload`, `rm -rf`, `write erase` and the like.
- **Disconnect** closes the sessions and keeps the tabs; **Reconnect** brings all of them back
  with one click. They are new sessions: what was running in the old ones is gone.

---

## The console

- **It picks up where you left it.** Opening DuckTerm again, the tabs that were open come back, connected and arranged
  as they were, with the text of their consoles above. Close a tab, open that connection again, and its text is
  there too. **`clear`** in a session forgets it for good. With a vault, tabs and text are encrypted and come back
  after the password. Two switches in **Settings** turn this off.
- **A connection that drops comes back by itself**, less and less often, in the same tab and with the text still
  there. It is a new session: what was running in the old one is gone. After a refused login it does not insist, and a switch in **Settings › Groups** turns it off.
- **Record to a file**, in the right click on a tab, writes the session as plain text in the downloads folder; a red dot
  tells it is on.
- **Text you can scan.** IP and MAC addresses, interfaces, paths, good and bad outcomes get a
  colour as they appear. DuckTerm does it on the screen, so it works on a switch as on a server, with
  nothing installed there; what a program has already coloured stays as it is.
- **Commands complete themselves from what you have already typed**: first on the same machine, then
  in its group, then everywhere. The right arrow, or a click, accepts. Passwords are not
  echoed and so are never recorded; a command that starts with a space is not either.
- **The fastest shell for this computer** opens by default under **Local**: `bash` on Linux, `zsh` on macOS,
  `cmd` on Windows. The others found on the machine are in the page of the **+**.
- **Files with their icons.** In the shells of this computer the prompt is two lines, the folder in
  small and an orange `❯`, and `ls` draws an icon for every file; `ls` with other options is the
  usual one. Your own configuration is read first and never modified, a Starship prompt or an `ls` replaced
  by `eza` or `lsd` is left alone, and one switch turns it all off. On Windows only the prompt changes.
  The symbols of [Nerd Fonts](https://www.nerdfonts.com) are built in, so the prompts and `eza` of
  your servers show theirs too.
- **The window comes back as you left it**: size, position, maximized or not. On Linux with Wayland the
  position is up to the system.
- **A drop of water** when a tab opens and when a connection succeeds; the rest is silent, and **Sounds**
  turns it off. On Linux it needs `pw-play`, `paplay` or `aplay`.

The wheel at the top right opens **Settings**: the sections on the left, a search that takes you to the
right row, and every change applied at once. **Esc**, or any tab, goes back. **Window transparency**, in **Appearance**, lets you glimpse
what is behind; the text and the bar at the top stay solid. On Linux it needs a desktop with a compositor.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/settings-dark.png">
  <img src="assets/readme/settings-light.png" alt="The settings: on the left a search box and the sections, each with its coloured tile, on the right Appearance with the language, the theme chosen from three small pictures, the window transparency and the colours of the terminal" width="900">
</picture>

## On a phone

- **It opens on your connections**: tap one to open it, hold it to change it.
- **Two rows of keys** above the keyboard: Esc, Tab, Ctrl, Alt, the arrows, the symbols a phone hides. Held down, they repeat.
- **Hold a word** in the console to select it, slide to extend, then **Copy** or **Paste**. **Two fingers** change the size of the text.
- **Back** goes up one page; from a console it leaves DuckTerm open behind.

---

## Connections

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/connections-dark.png">
  <img src="assets/readme/connections-light.png" alt="Settings, Connections: the saved connections with their icons, divided by group, each with its switch, and next to them the few fields of an SSH connection" width="900">
</picture>

| | |
|---|---|
| **SSH** | password, private key, agent, keyboard-interactive; jump hosts; local, remote and dynamic forwarding; agent forwarding, off unless you ask for it; the tab says which key exchange is in use, and **Classic exchange** appears in the bar when it is not post-quantum |
| **Telnet**, **TCP** | saved user and password, typed once when the device asks; login scripts: wait for a text, send a line |
| **Serial** | speed, bits, parity and flow control, saved user and password (not on Android) |
| **Local** | a shell of this computer, or any program |

**DuckTerm opens on a local shell.** The **+** after the last tab opens a page with everything one click away: the
shells of this computer, the groups, the saved connections. If the vault is locked it asks for the password there, and
the local shells work all the same.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/open-dark.png">
  <img src="assets/readme/open-light.png" alt="The page of the +: the shells of this computer, the groups and the saved connections as tiles with their icons" width="900">
</picture>

Connections are added in **Settings › Connections**. **Test** signs in with the data in the form, says how it went and
closes, without running anything; **Test all** does it for the whole list.

**536 icons** of systems, network brands, NAS, AI tools and applications tell tabs apart at a glance: **Icon** in
the form, or a right click on the tab; groups have
their own, in the right click on their tab. **Import from other programs**, in **Settings › Vault**, brings in
the connections of OpenSSH, PuTTY and Tabby you already have; passwords stay where they are.

Any saved connection is also a template: **Copy** fills a new one with its data, and the **+** at the
bottom of the list starts from an empty form.

What Tabby has and DuckTerm does not: X11 forwarding, Zmodem, plugins and HTTP proxies.

---

## Encryption

**The saved connections, passwords included, are in a vault that opens with one password.**

| Step | With |
|---|---|
| password → key | Argon2id |
| vault key | ML-KEM-1024 **and** X25519, a new exchange at every save |
| contents | XChaCha20-Poly1305, which also reveals any change |

**What post-quantum means here.** Whoever copies `vault.duck` alone cannot open it, today or
with a quantum computer. Whoever copies `key.duck` **too** is stopped only by your password and by
the cost of Argon2id: choose a long one. There is no recovery for a forgotten password.

On the network, SSH proposes `mlkem768x25519-sha256` first; **More options** can refuse
servers without a post-quantum exchange. Telnet and raw TCP are not encrypted at all.

| File | Contents |
|---|---|
| `vault.duck` | the connections, encrypted |
| `key.duck` | the vault keys, encrypted with the password |
| `history.duck` | the commands to suggest, encrypted with the same keys |
| `known_hosts.json` | the fingerprints of the servers, with the host names hashed |
| `tabs.duck`, `console/*.duck` | the open tabs and the text of the consoles, sealed for the vault; without a vault they are plain files only you can read, with no passwords in the list of tabs |
| `public.duck` | the public half of the vault key: it seals the text while the vault is locked, and opens nothing |
| `settings.json` | theme, font size and other preferences, in clear |

They are in `%APPDATA%\duck\DuckTerm`, `~/.config/duck/DuckTerm` or
`~/Library/Application Support/duck/DuckTerm`; `DUCKTERM_HOME` moves them.

---

## Building

Requires stable Rust; on Linux also `libudev-dev`.

```bash
cargo test
cargo build --release
packaging/linux/build.sh     # .deb and .tar.gz
packaging/macos/build.sh     # .dmg, on a Mac with both targets built
android/build.sh             # .apk, with the Android SDK, the NDK, Gradle and cargo-ndk
```

GitHub Actions does the same for every platform when the version in `Cargo.toml` changes.
With the secrets `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD` and
`ANDROID_KEY_ALIAS` every APK has the same signature; without them the key is thrown away, and
a new version installs only after removing the old one.

---

## Project layout

```
src/app.rs, src/app/panes.rs   the window, tabs, panes and everything that is dragged
src/layout.rs                  how panes divide a window
src/group.rs, src/capture.rs   the common shell, and reading an answer up to the prompt
src/session/                   SSH, Telnet, TCP, serial and local shells
src/files.rs, src/sight.rs     moving files over SFTP, and finding their names in the text
src/import.rs                  the connections of OpenSSH, PuTTY and Tabby
src/view.rs, src/term.rs       drawing the terminal and its keyboard
src/session/dress.rs, src/ls.rs the prompt and the file list of the local shells
src/motion.rs                  how things open and close
src/lang.rs, src/lang.txt       every text of the interface, one block per text, one line per language
src/tint.rs, src/history.rs    the colours of the text and the commands to suggest
src/vault.rs                   the encrypted vault
tests/                         SSH and groups against a real sshd
android/, packaging/           the packages of every platform
tools/                         draws the icons
```

---

## A note on use

DuckTerm types commands on real machines, on many at once if you ask it to. Use it on
systems you manage, or where you are authorised.

---

## License

MIT — see [LICENSE](LICENSE). The interface is set in Special Gothic, the terminal in
Martian Mono. Colour schemes come from Tabby; brands and icons belong to
their owners: [third-party notices](THIRD-PARTY-NOTICES.md).
