# DuckTerm guide

Everything DuckTerm does, in detail. For the short version, and the downloads, see the [README](../README.md).

[Dragging](#everything-by-dragging) · [Files](#files) · [Groups](#groups) · [Console](#the-console) ·
[Phone](#on-a-phone) · [Connections](#connections) · [Encryption](#encryption) · [Updates](#updates) ·
[Packages](#packages)

## Start without a mouse

On first launch, create a vault, import a DuckTerm backup or try a private session. Private mode applies to new sessions until you switch it off. A shell can still keep its own history.

Use **Ctrl+Shift** (on macOS, **Command**) with **N** for the connection picker, **D** to open the picker in a new pane on the right, **E** to toggle the file explorer where available, or **O** to move to the next pane. **Ctrl+comma** (**Command+comma** on macOS) opens Settings. Close any confirmation dialog first.

The confirmation for risky commands in groups and agents is a warning, not a sandbox. It recognises common nested commands and destructive options, but cannot predict what an alias, script or remote program does. Check the targets and use restricted accounts.

## Everything by dragging

**No key combination to learn.** Take a tab, or the title of a pane, and put it where
you want it. The panes slide into the new arrangement while you are still dragging, contents
included, and the tabs open a gap: what you see is what you get when you let go.

| Drag | Onto | What happens |
|---|---|---|
| a connection, a local shell or an agent on the start page | either side of the page | it opens on its own |
| a connection, a local shell or an agent on the start page | anywhere on a group of the same page, or a tab | it opens inside that group, for now; the saved group does not change. On a single console the two become a group |
| a group on the start page, by its title | either side of the page, or the bar | the whole group opens |
| a group on the start page | another group | its connections open there too, for now |
| a group on the start page | a single console | the group opens and takes that console in |
| a tab | another place in the bar | the tabs change order |
| a tab | the side of a terminal | the window splits on that side, as many times as you like; two consoles that meet become a group, with a common shell below only when at least two non-agent connections are present |
| the title of a pane | another pane | it moves to that side; on the centre, the two swap |
| the title of a pane | the edge of the window | it takes the whole side |
| the title of a pane | the bar | it becomes a tab again |
| a line between two panes | anywhere | one grows, the other shrinks, and when it can shrink no more it pushes the next; it stops by itself halfway or in line with the others; a double click makes them equal |
| the point where lines cross | anywhere | they move together, in both directions |
| a tab or a pane | the line between two panes | in the middle it goes between them, near the top above both, near the bottom below both |
| a tab or a pane | the tab of a group | it goes inside, just for now; what is saved does not change |
| a tab or a pane | the tab of a single console | hold it there for a moment: the two become a group. Moving past only changes the order |
| a saved connection | a pane, the bar | it opens there; onto another group of the list, in the settings, it changes group |

When the tabs are too many only their icons stay; the one under the pointer shows its name.
Holding a tab over another one for half a second opens that one, to drop it inside.
**Esc** leaves everything as it was, a line you are moving included. A double click on the title of a pane, or its right click, enlarges it to the whole
window and back. The empty part of the bar moves the window. On a phone, sliding along the bar scrolls it: pull the tab down to move it.

## Startup scripts for saved local terminals

Open **Settings → Connections → New connection → Local**, choose an interactive shell and optionally a starting folder.
Enable **Startup script**, enter one complete command per line, give the profile a name and **Save** it.
Open that profile to run the commands in the same shell, for example:

```sh
cd ~/Desktop/DuckTerm
git status
```

- The initial delay is in milliseconds. DuckTerm waits for a quiet prompt **before each command**.
  zsh, fish and recent bash say themselves when they wait for a command, so any prompt works. For other shells with
  a custom prompt, enter its literal suffix. Automatic recognition is a heuristic, not evidence that
  the previous command succeeded. Use `cd ~/Desktop/DuckTerm && git status` when success matters.
- Typing cancels unsent lines. A prompt not recognized within 30 seconds after the initial delay stops
  further sends. Avoid multi-line shell constructs, interactive questions and secrets. Commands can be
  recorded in shell history and scrollback even though the saved profile is encrypted in the vault.
- Restoring tabs does **not** run the script by default. Enable this separately on a saved profile only
  for commands safe to repeat. Copied and imported scripts stay disabled until reviewed and enabled.
  The script never inherits SSH commands from a group or types into a directly launched agent.
- DuckTerm asks before closing a pane, window or the application when it detects an active job.
  Detection is not guaranteed. Restoring scrollback does not restore a running process.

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
| click, or draw a rectangle from an empty spot | files are picked; Shift extends, Ctrl adds, the checkboxes add and remove one at a time; a click on empty space clears them |
| double click | a folder opens, a file opens with the program your system gives it, even from a server |
| drag a name | on a folder, a tab or a piece of the path it moves there, with Ctrl it is copied; between machines you are asked |
| drag a tab to an edge | the panel splits in two; drag it back onto the other tabs to join them |
| **+** beside the tabs | the same folder again, this computer, or any connected server |
| type | the list is filtered at once; the button beside the filter searches the subfolders too |
| space bar, or the eye | text, pictures and folders are shown there, without opening them |
| right click | open beside, open a console here, copy, cut, paste, duplicate, copy the path, size of a folder, move, rename, delete |
| click a column | sorts by it, again to turn it around |
| the squares, next to the star | large icons side by side, with name and size below, the full name and the date on hover; press again for the list |
| the **+** | another folder of this computer or of the machine of the tab; other machines only if they are in the same group |
| the star | favourite folders of that machine, and the recent ones |

- **Editing a remote file.** The editor works on a private local copy. DuckTerm only sends a save back automatically
  when the remote size and modification time can be checked and still match. These checks do not detect every
  concurrent edit. If verification fails or the remote file changes or disappears, automatic upload stops.
  Enter `R` to check again, `C` to compare when offered (up to 64 KiB), or `S` to save a new **local** file
  using an absolute path. Cancel leaves the draft on disk. On restart DuckTerm lists unsent local copies;
  it does not upload them. Old synchronized copies may be removed after a week. Protect local drafts as sensitive data.
- **Single-click** a file to select it and focus its pane. Drag a rectangle to select several. **Ctrl+C and Ctrl+V** work between folders, between machines and with the rest of the computer: files copied on a server can be
  pasted on the desktop as soon as the strip says they are ready, up to 512 MB. Bigger ones are dragged out.
- **Del** asks before removing multiple items or a remote folder. **Undo** restores all pending items on that machine.
  Each new deletion restarts the six-second countdown for the whole batch. Local items go to the trash;
  remote items are deleted permanently. **Shift+Del** asks, then skips both the countdown and trash.
- **Rename together**: pick several files, right click, **Rename together…**. `{name}`, `{number}` and `{date}` become those of each
  file, a part of the name can be replaced, the extension stays. The list shows the new names before anything happens.
- **Undo** puts back the last move or rename. It never covers a file that took the
  place in the meantime.
- **From the keyboard**: arrows, Enter, Backspace to go up, Alt with the arrows for back and forward, F2, Del, F5,
  Ctrl+A, C, X, V, Z, Esc to go back to the terminal.
- The favourites of a server are kept in the vault, those of this computer in the settings.

## Inventory and quick groups

In **Connections**, enter an environment (one word, such as `prod`) and tags separated by commas.
On the new tab page, `#roma #edge env:prod` requires **both** tags and the exact environment.
A filter never doubles as an SSH address. Save it in the unlocked vault, or open the preview to see
which enabled profiles will open in a temporary group. This starts real sessions and their configured
startup scripts. It does not change the saved groups.

**Import** reads regular OpenSSH config files under `~/.ssh`, including relative paths, quoted names
and `*`/`?` in the filename. Limits: 8 levels, 64 file attempts, 1 MiB total, 4096 entries per directory.
Conditional includes, paths outside this directory, Match blocks and unknown options are not interpreted.
Check the import summary for skipped directives (up to 64 notices); review proxy and remote commands
before connecting. The importer does not run Match commands.

## Groups

**Compare** starts in tabular mode (spacing between columns is ignored). For the latest run,
choose **Literal** to keep spaces and line endings, or **Key=value fields** to ignore field order
on lines made of simple assignments with distinct keys. Other lines remain literal in field mode.
The comparison and its clipboard copy identify approximate alignment for large differences.
Switching mode recomputes the comparison from captured output without rerunning the command.

**Batches and procedures:** a line of output is not proof of success. For an action, DuckTerm
requires a zero status from an OSC 133 D marker and no detected error before offering the next
step. A prerequisite or verification may instead require an explicit matching line and minimum
count. That is a text check, not proof of exit status. Missing evidence stops the procedure;
review the terminal before deciding what to do. Markers are terminal data, not authenticated receipts.

**One command, every machine, only the useful answers.** Give the same **Group** to several
connections, click it in the page of the **+** and type in the common shell. Agent tabs do not count toward the two connections needed to open the common shell automatically. They also start unchecked in the recipient menu: check an agent there to include it in shared commands, or uncheck it to stop. The command runs in the real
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
- **Output is not success.** If the shell emits OSC 133 D, DuckTerm shows the reported exit code when present.
  Otherwise a prompt is only an estimate of completion. `echo check; false` and `echo check; true` both print
  `check`; text alone cannot tell them apart. The agent's `[done]` does not mean exit status zero. Terminal
  markers can be printed by programs too: never use them as proof to authorize another operation.
- **Exit codes from your servers.** DuckTerm does not add anything to the commands it sends, so a plain Bash or Zsh over SSH gives
  *result not verified*. To see which machines failed, add one line on each server: in `~/.bashrc`
  `PROMPT_COMMAND='printf "\033]133;D;%s\007" "$?"'"${PROMPT_COMMAND:+;$PROMPT_COMMAND}"`, or in `~/.zshrc`
  `precmd() { printf '\033]133;D;%s\007' "$?" }`. Then the summary counts the codes, machine by machine.
- **Slow hosts.** After 120 seconds a pending result is uncertain. Continue observing to wait for a late
  answer without resending the command. A timeout does not stop the remote process.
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
- **Pagers advance automatically** (`--More--`). A reply goes only to sessions waiting at the displayed question.
  Password prompts are handled separately. If the target changes, clear the draft and review the new question.
  Password drafts are discarded. With no question displayed, input during a run goes to unfinished sessions.
- **Commands that can do damage ask first**: `reload`, `rm -rf`, `write erase` and the like. Turn it off in the question itself
  or in **Settings › Permissions**, where it can be turned on again.
- **Disconnect** closes the sessions and keeps the tabs; **Reconnect** brings all of them back
  with one click. They are new sessions: what was running in the old ones is gone.

**New group**, in **Settings › Groups**, asks for a name, a description and an icon. **Each group has its own page** there: add and
remove connections, change its name, description and icon, delete it (the connections stay). There you also write the **settings of the group** — user, key, proxy, login script, algorithms, tunnels —
which apply to all its connections wherever they have no choice of their own. A connection that has to do without them turns off
**Use the settings of the group**.

## AI agents

**Claude Code, Codex, Gemini, Hermes, OpenCode, Goose or any other command-line agent can work on the consoles of the group its tab is in.** Open it
from the page of the **+**, which shows the ones installed on this computer, and drop its tab on a group.

- **It asks once.** When its tab joins a group, DuckTerm asks whether to give it the group: while it stays there, or for 5, 15, 30
  or 60 minutes. The answer covers reading and running, on every connection of the group. **Also for connections you add later** is on:
  turn it off to give only the consoles open now. Those keep the permission when they reconnect; for the others, revoke it and let
  the agent ask again. With it on, a console that joins the group shows a line saying the agent can use it
  (not in local shells on Windows). It ends when the tab leaves the group, the time runs out, you revoke it or the vault locks; only then does it ask again.
  An agent typed by hand in a shell is asked the first time it uses the group.
- **Each group can have its own rule**, in **Settings › Permissions** or on the page of the group: ask once, read only, run
  without asking, or never. The same page lists the agents that have access now.
- **It reaches SSH, Telnet, serial and local consoles of that group, and nothing else.** The common shell stays yours: agents
  neither read it nor write in it.
- **You see everything it does.** Its commands run in the real consoles, below a line that says **● agent**, and stay in the text.
  Its tab has the same mark. (On Windows, in local shells, the line is missing: the commands are still there.)
- **Commands that can do damage ask for you every time**, whatever the group allows, unless you turn it off in
  **Settings › Permissions**.
- **One agent can direct the others.** Right click on an agent in a group, **Make orchestrator**: it sees the other agents of the
  group, gives them tasks, waits for them and reads their answers (`ask_agent`, or `DuckTerm --agent ask`). There is one per group,
  marked with a crown; it stops when its tab leaves the group. The other agents do not see each other. Its messages count as yours for
  the agent that receives them, so choose an agent you trust.
- **Safe mode** is in the shield menu at the top right and in **Settings › Permissions**. Turned off, agents read and run in their
  group at once, with no permission and no confirmation, even for commands that delete or shut down. A red dot stays on the
  shield. Groups set to read only or never keep their rule, and a locked vault still denies access.
- **Take back the agent's permission**, on its tab, or **Revoke** in **Settings › Permissions**, clears the current consent. For standing read or run access,
  **Block the agent** stops access for that tab without changing the policy of other tabs. Blocking survives moving the tab to another group;
  it cannot undo commands already sent. Locking the vault also denies access.

**Open the vault first.** Without an open vault, agents cannot access group consoles. Claude Code, Codex, OpenCode and Goose find DuckTerm by themselves, opened from the **+** or
typed by hand in a local shell. Gemini CLI and Hermes keep the list of their tools in a file of their
own: the first time you start them, either way, DuckTerm asks to add itself there. Press Enter and it is done, once and for all.
Outside DuckTerm it offers them nothing.

For `claude`, `codex`, `hermes` and `gemini` typed by hand, the shell must have the look of DuckTerm (**Settings › Sessions**, on by default) and be
bash, zsh, fish, PowerShell or cmd. Any other agent that speaks MCP can be given the command `DuckTerm --mcp`, and one that
does not can run `DuckTerm --agent help`. API keys go in **Settings › Permissions › Agent keys** and reach only the agents opened from
the **+**.

**Worth knowing:** an agent reads what the machines print, and a text on a machine can try to give it orders. The list of
dangerous commands catches the common ones, not every one. For machines that matter, choose **read only**.

## The console

- **It picks up where you left it.** Opening DuckTerm again, the tabs that were open come back, connected and arranged
  as they were, with the text of their consoles above. Close a tab, open that connection again, and its text is
  there too. **`clear`** in a session forgets it for good. With a vault, tabs and text are encrypted and come back
  after the password. Two switches in **Settings › Sessions** turn this off.
- **A connection that drops comes back by itself**, less and less often, in the same tab and with the text still
  there. It is a new session: what was running in the old one is gone. After a refused login it does not insist, and a switch in **Settings › Sessions** turns it off.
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
- **More consoles together**: one below the other upright, side by side when you turn the phone. When they do not fit, as while you
  type, you see one at a time: the row of names above switches. The button in a pane's title enlarges it.
- **Back** goes up one page; from a console it leaves DuckTerm open behind.

**On iPhone and iPad** a second tap on the console hides the keyboard. There is no local shell and no serial port, and iOS suspends
an app left in the background: its connections drop and are opened again when you come back.

## Connections

| | |
|---|---|
| **SSH** | password, private key, agent, keyboard-interactive; jump hosts, SOCKS5 and HTTP proxies, proxy commands; local, remote and dynamic tunnels; agent and X11 forwarding, off unless you ask for them; the tab says which key exchange is in use, and **Classic key exchange** appears in the bar when it is not post-quantum |
| **Telnet**, **TCP** | saved user and password, typed once when the device asks; login scripts: wait for a text, send a line |
| **Serial** | speed, bits, parity and flow control, saved user and password (not on Android) |
| **Local** | a shell of this computer, or any program |

**DuckTerm opens on the tabs you left**, or on the page to choose one from when there are none. The **+** after the last tab opens that page, with everything one click away. From the top: your
favourites, the last ones you opened, the shells of this computer, the AI agents, then the saved connections split by group, with
those without a group at the end. **Open all**, next to the name of a group, opens it whole. If the vault is locked it asks for the
password there, and the local shells work all the same.

**Favourites.** Point at a connection, a group, a shell or an agent and press the star: it stays at the top of the page, in the order
you added it, until you press the star again. The same is in the right click, or in a long press on the phone, and in the lists of
**Settings › Connections**. Favourites are kept in the vault and follow a connection or a group that changes name.

**Settings › Connections** opens on the list, two to a row and split by group: click one to change it, ▶ to open it, right-click for
the rest. **New connection** asks for the type, then the details. From there **Start** opens the window and saves nothing, while
**Save…** asks for a name, an icon and one of your groups first. **Back** is always at the lower left; leaving a saved connection with
changes asks whether to save or discard them. **Test** signs in with the data in the form, says how it went and
closes, without running anything; **Test all** does it for the whole list.

**745 icons** of systems, network brands, NAS, game servers, media tools, AI tools and applications tell tabs apart at a glance: **Icon** in
the form, or a right click on the tab; groups have
their own, in the right click on their tab. **Import from other programs**, in **Settings › Vault**, brings in
the connections of OpenSSH, PuTTY and Tabby you already have; passwords stay where they are.

Any saved connection is also a template: **Copy** fills a new one with its data.

**Advanced** has five pages, named as in the SSH documentation in every language:

| | |
|---|---|
| **Network** | Direct, Jump host, ProxyCommand, SOCKS5 or HTTP, with the way through drawn; how long to wait for the server, how often to check that it is alive, and after how many silences to give up |
| **Session** | clear the screen after signing in, hide the banner, one connection for several tabs, go back to the same folder when reconnecting, agent and X11 forwarding, terminal name, environment variables |
| **Login** | a script typed as soon as the shell is ready, and answers to texts: wait for one, then type another |
| **Algorithms** | ciphers, key exchange, integrity, server keys, compression. Untouched, DuckTerm chooses; the weak ones are off |
| **Tunnel** | the ones to open every time |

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
Commands that would start on this computer (`ProxyCommand`, local commands) and the variables of the agents are listed before
importing, and arrive only if you tick them. An imported connection never takes the password of a group you already had.

**Locks by itself**, in **Settings › Vault**, decides it: when DuckTerm closes, when the computer restarts, after some
minutes without touching DuckTerm (the open sessions stay connected), or never. With the last two the system keeps
the key, so whoever uses your account on that computer opens the vault:

| System | Until the computer restarts | Always |
|---|---|---|
| Windows | DPAPI, in a registry key that Windows drops at sign-out | DPAPI, in `open.duck` |
| macOS | Keychain, tied to that start of the computer | Keychain |
| Linux | in memory, in `XDG_RUNTIME_DIR` | Secret Service, if `secret-tool` is installed |

Closing the vault by hand always takes the key away.

**Turning off the protections against agents is written in the vault too.** Safe mode and the confirmation of agents' risky commands
are preferences, in a file that any program of yours can rewrite, an agent included. If the vault has no record that you turned them
off, DuckTerm turns them back on and says so. After an update from a version without this check, turn them off once more.

**On Linux other programs of the same user cannot read DuckTerm's memory**, where the passwords are while the vault is open, and it
leaves no core dump. An administrator still can.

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

## If something goes wrong

- **Tabs did not come back.** DuckTerm says whether the last save was damaged or unreadable. It reopens the one before when there is
  one, and keeps the damaged file in the data folder with a name ending in `damaged`. Saved connections are in the vault, not there.
- **Password change to be completed.** The new password already works; some console text is still sealed with the previous key. Free
  some disk space or fix the permissions of the data folder, then lock and open the vault: DuckTerm finishes by itself.
- **An update did not install.** The reason appears at the next start. If DuckTerm does not open at all after an update, the previous
  program is beside it until the new one has run for a while: `.DuckTerm.before` on Linux, `DuckTerm.old-….exe` on Windows,
  `.DuckTerm-vecchio-….app` on macOS. Give it back the original name. With the `.deb` there is no such copy: install the previous
  package from the releases page.
- **Keep a backup**: **Settings › Vault › Export** makes one file with everything, protected by the vault password in use at export time.

## Updates

**It updates itself.** Once a day DuckTerm asks GitHub whether there is a newer version; it sends nothing
about you or your connections. The new one is downloaded, its SHA-256 checked, and it takes the place of
the old one when you close the window. **Update** does it at once: it closes the open sessions, after telling you how many. On Windows
and with the Linux archive, if the new version ends with an error in its first seconds after **Restart now**, the previous one comes back,
tells you why and installs that version again only if you ask. On macOS, with the `.deb`, or when the update is installed as you close the
window, nobody is there to notice: see [If something goes wrong](#if-something-goes-wrong). The `.deb` asks for the administrator password; on iPhone and iPad the button opens the download page.
**Automatic updates**, in the settings, turns it off.

**On Android** DuckTerm only tells you that there is a new version. Press **Update** and it downloads the APK, checks its signature
and SHA-256, and installs it over the app: connections and vault stay. The first time Android asks you to allow DuckTerm to install
apps; from Android 12 on, later updates usually need no other confirmation. Open sessions close, and you open DuckTerm again.
**On iPhone and iPad** an app cannot replace itself: install the new `.ipa` over the old one with AltStore or Sideloadly.

**Manifest signature.** New builds require an embedded release signer and a valid signature for the exact version
before installing an update. An empty signer list disables installation, not verification. Older versions
may only check the hash. See [release signing and transition](signing.md) before upgrading.

## Packages

**The Windows installer is DuckTerm itself**, under a name that contains *Setup*. It copies the program to
`%LOCALAPPDATA%\Programs\DuckTerm`, where it can go on updating itself. `DuckTerm-Setup.exe /S` installs without a window,
`DuckTerm.exe --uninstall /S` removes it; what is in the data folder is never touched.

Stable Android builds require a persistent signing key and a matching certificate fingerprint.
Do not remove the old app to try an update: its private data may be erased. Verify a separate restore
of an external backup first. See [Android migration](android-migration.md).

On macOS, `APPLE_CERTIFICATE_BASE64` (a *Developer ID Application* certificate, `.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_ID`,
`APPLE_APP_PASSWORD` and `APPLE_TEAM_ID` have the app signed and notarized by Apple, and it opens without questions; without them
the first launch must be allowed by hand.
