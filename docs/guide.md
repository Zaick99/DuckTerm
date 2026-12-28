# DuckTerm guide

Everything DuckTerm does, in detail. For the short version, and the downloads, see the [README](../README.md).

[Dragging](#everything-by-dragging) · [Files](#files) · [Groups](#groups) · [Console](#the-console) ·
[Phone](#on-a-phone) · [Connections](#connections) · [Encryption](#encryption) · [Updates](#updates) ·
[Packages](#packages)

## Everything by dragging

**No key combination to learn.** Take a tab, or the title of a pane, and put it where
you want it. The panes slide into the new arrangement while you are still dragging, contents
included, and the tabs open a gap: what you see is what you get when you let go.

| Drag | Onto | What happens |
|---|---|---|
| a tab | another place in the bar | the tabs change order |
| a tab | the side of a terminal | the window splits on that side, as many times as you like; two consoles that meet become a group, with its common shell below |
| the title of a pane | another pane | it moves to that side; on the centre, the two swap |
| the title of a pane | the edge of the window | it takes the whole side |
| the title of a pane | the bar | it becomes a tab again |
| a line between two panes | anywhere | one grows, the other shrinks, and when it can shrink no more it pushes the next; it stops by itself halfway or in line with the others; a double click makes them equal |
| the point where lines cross | anywhere | they move together, in both directions |
| a tab or a pane | the line between two panes | in the middle it goes between them, near the top above both, near the bottom below both |
| a tab or a pane | the tab of a group | it goes inside, just for now; what is saved does not change |
| a saved connection | a pane, the bar | it opens there; onto another group of the list, in the settings, it changes group |

When the tabs are too many only their icons stay; the one under the pointer shows its name.
Holding a tab over another one for half a second opens that one, to drop it inside.
**Esc** leaves everything as it was, a line you are moving included. A double click on the title of a pane, or its right click, enlarges it to the whole
window and back. The empty part of the bar moves the window. On a phone, sliding along the bar scrolls it: pull the tab down to move it.

## Files

**Every SSH session also moves files**, over the same connection, with nothing to configure.

| Do this | What happens |
|---|---|
| paste or drop files on an SSH session | they are uploaded to the folder the shell is in, folders included |
| do it on the common shell of a group | they go to every machine of the group that is connected over SSH |
| press on a name printed by `ls` and pull it out of the window | a copy lands on your desktop |
| right click on a name printed by `ls` | **Open** it with its program, or **Download** it, folders included, to your downloads folder |
| select several names first, then pull the selection | all of them, in one go |
| pull it onto another pane | from one machine to the other, or into the folder of a local shell |
| drop files on a local shell | their paths are typed, quoted |

- **The folder icon** next to the wheel opens the file explorer beside the terminal; the button in its corner gives it the whole
  window. It is described [below](#the-file-explorer).
- **The local shell has the same panel**: it follows the folder you `cd` into. Double click opens a file with its program,
  dragging it onto the shell types its path, onto an SSH session uploads it. On Windows the folder is read from DuckTerm's own
  prompt: with a prompt of yours the panel opens on your home folder and does not follow.
- **Names in the text are checked** against the folder that was listed, so ordinary words are never taken for files. Inside
  the terminal, dragging selects as always.
- **Move…**, in the menu of a file, keeps it at hand while you walk through the folders: **Move here** puts it there.
- **From one machine to another** you choose where you drop it: **Move here** or **Copy here**. A move takes the original
  away only after the whole copy is there, and only what was copied and has not changed since. Anywhere else, desktop and
  groups included, it is a copy.
- **A file takes its place only when it is complete**, and an existing one is replaced only if you say so.
- Files pulled out always go to the desktop, whichever folder is under the pointer; **Download** uses the downloads folder. With
  Wayland the system may not tell where files dropped from other programs land: they go to the active pane.
- It needs SFTP on the other side. Not on Android.

### The file explorer

| Do this | What happens |
|---|---|
| click, or draw a rectangle from an empty spot | files are picked; Shift extends, Ctrl adds, the checkboxes do it one by one |
| double click | a folder opens, a file opens with the program your system gives it, even from a server |
| drag a name | on a folder, a tab or a piece of the path it moves there, with Ctrl it is copied; between machines you are asked |
| drag a tab to an edge | the panel splits in two; drag it back onto the other tabs to join them |
| **+** beside the tabs | the same folder again, this computer, or any connected server |
| type | the list is filtered at once; the button beside the filter searches the subfolders too |
| space bar, or the eye | text, pictures and folders are shown there, without opening them |
| right click | open beside, open a console here, copy, cut, paste, duplicate, copy the path, size of a folder, move, rename, delete |
| click a column | sorts by it, again to turn it around |
| the star | favourite folders of that machine, and the recent ones |

- **Files of a server open here** and go back by themselves: every time you save, the new version is sent where it came from. If the
  file changed there in the meantime you are asked first. A text without a program opens in the notepad; scripts are opened as
  text and programs are only downloaded, never run. The copies stay in a private folder and are removed after a week.
- **Ctrl+C and Ctrl+V** work between folders, between machines and with the rest of the computer: files copied on a server can be
  pasted on the desktop as soon as the strip says they are ready, up to 512 MB. Bigger ones are dragged out.
- **Del removes at once**, and **Undo** stays there for six seconds. Files of this computer go to its trash; a server has none, so
  after that they are gone. Shift+Del asks, and skips the trash.
- **Rename together**: pick several files, right click, **Rename together…**. `{name}`, `{number}` and `{date}` become those of each
  file, a part of the name can be replaced, the extension stays. The list shows the new names before anything happens.
- **Undo** puts back the last move or rename. It never covers a file that took the
  place in the meantime.
- **From the keyboard**: arrows, Enter, Backspace to go up, Alt with the arrows for back and forward, F2, Del, F5,
  Ctrl+A, C, X, V, Z, Esc to go back to the terminal.
- The favourites of a server are kept in the vault, those of this computer in the settings.

## Groups

**One command, every machine, only the useful answers.** Give the same **Group** to several
connections, click it in the page of the **+** and type in the common shell. The command runs in the real
session of each machine, and **Matches** shows only the ones that found
something: `show mac address-table address 0011.22aa.bbcc` answers with the one switch that
has it, `find / -name app.conf` with the servers that have the file.

- **All the consoles at once.** Opening a group lays its machines out in a grid, ten of them as
  4 + 3 + 3, with the common shell below; the text shrinks to keep 80 columns. **Tabs** gives
  each console its own tab back, **Grid** gathers them again.
- **A group on the fly.** Drop a console onto another one: they form a group for as long as they stay together. Closing
  or pulling out consoles until one is left removes the common shell, and that console takes the whole tab.
- **Every line says who wrote it.** The answers are one plain console, with the name of the machine
  in front; a click on the name goes to its session.
- **Green or red, at a glance.** A command that worked everywhere turns green, one that failed somewhere turns red, and the
  machines are counted below. `apt upgrade` and the like take one line per machine; the arrow beside the name opens the log, at the
  error if there is one. DuckTerm reads the text, not the exit code.
- **Tables and addresses, tidied up.** `ip a`, `df`, `docker ps`, `show interfaces status`, `show vlan`, `swctrl port show` and many
  more get a dot for their state, and what is not in use is folded into one line. **All** shows the answer as it came.
- **Add just for now**, in the right click on the tab of a group, lends it a connection of another group
  until you close it; what is saved does not change. Dropping a tab on it does the same.
- **A connection turned off**, with its switch in **Settings › Connections**, stays out of the group without
  being deleted.
- **Reopen** lists the consoles of the group you closed: a click brings one back with the others.
- **Long lines wrap**, with the name of the machine on the first row.
- **`clear`** erases the common console, **`clear all`** the ones of the machines too. **`clean`** and **`clean all`** only
  scroll it up: what was there is still above. The two words do the same in every single console.
- **Errors** collects the error lines of every machine in one list, Cisco messages of severity
  0 to 3 included.
- **It waits for the prompt**, so a long `apt update` shows its state machine by machine, and ends
  as done or **with errors** when the output says so.
- **Pagers go on by themselves** (`--More--`), and a question such as the `sudo` password is
  answered once for everybody.
- **Commands that can do damage ask first**: `reload`, `rm -rf`, `write erase` and the like.
- **Disconnect** closes the sessions and keeps the tabs; **Reconnect** brings all of them back
  with one click. They are new sessions: what was running in the old ones is gone.

**The group has its own page**, in **Settings › Groups**: add and remove connections, rename it, change its icon, delete it (the
connections stay). There you also write the **settings of the group** — user, key, proxy, login script, algorithms, tunnels —
which apply to all its connections wherever they have no choice of their own. A connection that has to do without them turns off
**Use the settings of the group**.

## AI agents

**Claude Code, Codex, Gemini, Hermes, OpenCode, Goose or any other command-line agent can work on the consoles of the group its tab is in.** Open it
from the page of the **+**, which shows the ones installed on this computer, and drop its tab on a group.

- **It asks first.** The first time it tries, DuckTerm asks for your permission; in **Settings › Groups** each group can instead
  let agents only read, let them run commands, or keep them out.
- **It reaches SSH, Telnet, serial and local consoles of that group, and nothing else.** The common shell stays yours: agents
  neither read it nor write in it.
- **You see everything it does.** Its commands run in the real consoles, below a line that says **● agent**, and stay in the text.
  Its tab has the same mark. (On Windows, in local shells, the line is missing: the commands are still there.)
- **Commands that can do damage ask for you every time**, whatever the group allows.
- **Take it out of the group and it is out.** Moving or closing the tab ends the access at once; so does **Revoke the agent's
  permission**, in the right click on it.

**There is nothing to configure.** Claude Code, Codex, OpenCode and Goose find DuckTerm by themselves, opened from the **+** or
typed by hand in a local shell. Gemini CLI and Hermes keep the list of their tools in a file of their
own: the first time you start them, either way, DuckTerm asks to add itself there. Press Enter and it is done, once and for all.
Outside DuckTerm it offers them nothing.

For `claude`, `codex`, `hermes` and `gemini` typed by hand, the shell must have the look of DuckTerm (**Settings › Local shell**, on by default) and be
bash, zsh, fish, PowerShell or cmd. Any other agent that speaks MCP can be given the command `DuckTerm --mcp`, and one that
does not can run `DuckTerm --agent help`. API keys go in **Settings › Vault › Agent keys** and reach only the agents opened from
the **+**.

**Worth knowing:** an agent reads what the machines print, and a text on a machine can try to give it orders. The list of
dangerous commands catches the common ones, not every one. For machines that matter, choose **read only**.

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

## On a phone

- **It opens on your connections**: tap one to open it, hold it to change it.
- **Two rows of keys** above the keyboard: Esc, Tab, Ctrl, Alt, the arrows, the symbols a phone hides. Held down, they repeat.
- **Hold a word** in the console to select it, slide to extend, then **Copy** or **Paste**. **Two fingers** change the size of the text.
- **Back** goes up one page; from a console it leaves DuckTerm open behind.

**On iPhone and iPad** a second tap on the console hides the keyboard. There is no local shell and no serial port, and iOS suspends
an app left in the background: its connections drop and are opened again when you come back.

## Connections

| | |
|---|---|
| **SSH** | password, private key, agent, keyboard-interactive; jump hosts, SOCKS5 and HTTP proxies, proxy commands; local, remote and dynamic tunnels; agent and X11 forwarding, off unless you ask for them; the tab says which key exchange is in use, and **Classic exchange** appears in the bar when it is not post-quantum |
| **Telnet**, **TCP** | saved user and password, typed once when the device asks; login scripts: wait for a text, send a line |
| **Serial** | speed, bits, parity and flow control, saved user and password (not on Android) |
| **Local** | a shell of this computer, or any program |

**DuckTerm opens on the tabs you left**, or on the page to choose one from when there are none. The **+** after the last tab opens that page, with everything one click away: the
shells of this computer, the groups, the saved connections. If the vault is locked it asks for the password there, and
the local shells work all the same.

Connections are added in **Settings › Connections**. **Test** signs in with the data in the form, says how it went and
closes, without running anything; **Test all** does it for the whole list.

**638 icons** of systems, network brands, NAS, game servers, media tools, AI tools and applications tell tabs apart at a glance: **Icon** in
the form, or a right click on the tab; groups have
their own, in the right click on their tab. **Import from other programs**, in **Settings › Vault**, brings in
the connections of OpenSSH, PuTTY and Tabby you already have; passwords stay where they are.

Any saved connection is also a template: **Copy** fills a new one with its data, and the **+** at the
bottom of the list starts from an empty form.

**More options** has five pages:

| | |
|---|---|
| **Route** | direct, through another saved connection, a program (`ProxyCommand`), a SOCKS5 or an HTTP proxy; how long to wait for the server, how often to check that it is alive, and after how many silences to give up |
| **Session** | clear the screen after signing in, hide the banner, one connection for several tabs, go back to the same folder when reconnecting, agent and X11 forwarding, terminal name, environment variables |
| **Login** | a script typed as soon as the shell is ready, and answers to texts: wait for one, then type another |
| **Algorithms** | ciphers, key exchange, integrity, server keys, compression. Untouched, DuckTerm chooses; the weak ones are off |
| **Tunnels** | the ones to open every time |

**Tunnels while you work.** Right click on the tab of an SSH session, **Tunnels**: open a local, remote or SOCKS5 one, see who is
using it, turn it off and on. A click keeps it in the saved connection.

What Tabby has and DuckTerm does not: Zmodem and plugins.

## Encryption

**The saved connections, passwords included, are in a vault that opens with one password.**

| Step | With |
|---|---|
| password → key | Argon2id |
| vault key | ML-KEM-1024 **and** X25519, a new exchange at every save |
| contents | XChaCha20-Poly1305, which also reveals any change, with a secret of the vault: a file made by others is refused |

**What post-quantum means here.** Whoever copies `vault.duck` alone cannot open it, today or
with a quantum computer. Whoever copies `key.duck` **too** is stopped only by your password and by
the cost of Argon2id: choose a long one. There is no recovery for a forgotten password.

**Changing the password** makes new keys and encrypts everything again: the old password opens only the copies made before.
**What it cannot tell** is an old copy of all the files put back together: it opens as it was that day. The text of the consoles
is the one thing sealed without that secret, because it is saved while the vault is locked too.

**Everything in one file.** **Export**, in **Settings › Vault**, writes connections, groups, passwords, private keys, keys of the
agents, known servers and preferences in one `.duckterm` file, encrypted like the vault and opened only by the password the
vault has at that moment. **Import** on another computer, or drop the file on the window: if there is no vault yet, one is made
with that password. What you already have stays, unless you ask to replace it.

**Locks by itself**, in **Settings › Vault**, decides it: when DuckTerm closes, when the computer restarts, after some
minutes without touching DuckTerm (the open sessions stay connected), or never. With the last two the system keeps
the key, so whoever uses your account on that computer opens the vault:

| System | Until the computer restarts | Always |
|---|---|---|
| Windows | DPAPI, in a registry key that Windows drops at sign-out | DPAPI, in `open.duck` |
| macOS | Keychain, tied to that start of the computer | Keychain |
| Linux | in memory, in `XDG_RUNTIME_DIR` | Secret Service, if `secret-tool` is installed |

Closing the vault by hand always takes the key away.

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

## Updates

**It updates itself.** Once a day DuckTerm asks GitHub whether there is a newer version; it sends nothing
about you or your connections. The new one is downloaded, its SHA-256 checked, and it takes the place of
the old one when you close the window, or at once with **Update**. A session is never closed for an
update. The `.deb` asks for the administrator password; on phones the button opens the download page.
**Automatic updates**, in the settings, turns it off.

**Signed by hand.** With a public key in `assets/signers.pub`, one per line, DuckTerm installs a version only if its
`SHA256SUMS.txt` was signed with the matching private key, for that very version. The private key never goes to GitHub: whoever
took over the account could publish a file, not get it installed. A version not signed yet waits. To sign one, after the release is out:

```
curl -LO https://github.com/Zaick99/DuckTerm/releases/latest/download/SHA256SUMS.txt
ssh-keygen -Y sign -n duckterm -f duckterm-key SHA256SUMS.txt
```

and add `SHA256SUMS.txt.sig` to the files of the release.

## Packages

**The Windows installer is DuckTerm itself**, under a name that contains *Setup*. It copies the program to
`%LOCALAPPDATA%\Programs\DuckTerm`, where it can go on updating itself. `DuckTerm-Setup.exe /S` installs without a window,
`DuckTerm.exe --uninstall /S` removes it; what is in the data folder is never touched.

GitHub Actions builds every platform when the version in `Cargo.toml` changes. With the secrets `ANDROID_KEYSTORE_BASE64`,
`ANDROID_KEYSTORE_PASSWORD` and `ANDROID_KEY_ALIAS` every APK has the same signature; without them the key is thrown away, and
a new version installs only after removing the old one, vault included.

On macOS, `APPLE_CERTIFICATE_BASE64` (a *Developer ID Application* certificate, `.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_ID`,
`APPLE_APP_PASSWORD` and `APPLE_TEAM_ID` have the app signed and notarized by Apple, and it opens without questions; without them
the first launch must be allowed by hand.
