# DuckTerm Changelog

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.3.27] - 2027-01-02

### Added

- Reorder favourites by dragging them or using their context menu. Click a group heading to collapse or expand its connections.

### Changed

- Thin dividers separate sections on the start page, including groups with an **Open all** button. Settings navigation labels now use 17-point text without widening the sidebar.

### Fixed

- Search recognises usernames, ports, protocols and installed agent names. Off-screen connection tiles are no longer painted.

[Download DuckTerm 0.3.27](https://github.com/Zaick99/DuckTerm/releases/tag/v0.3.27).

## [0.3.26] - 2027-01-02

### Added

- **Favourites at the top of the start page.** Press the star on a connection, a group, a shell or an agent to keep it there, above the recent ones. It is also in the right-click menu, in a long press on the phone and in Settings › Connections. Favourites follow a connection or a group that changes name, and are not part of the files shared with a team.

### Changed

- **The start page is in order**: favourites, recent, this computer, AI agents, then the saved connections one group at a time, with those without a group at the end. **Open all** next to the name of a group opens it whole.
- A connection can be dropped anywhere on a group of the start page, not only on its name.
- What is already a favourite is not repeated among the recent ones.

### Fixed

- **On the phone the start page scrolls wherever you put your finger.** A finger that started on a tile used to hold the page still.
- While you drag something over the start page, a group you can drop it on is outlined instead of covered, so you can still read what is in it.

[Download DuckTerm 0.3.26](https://github.com/Zaick99/DuckTerm/releases/tag/v0.3.26).

## [0.3.25] - 2027-01-02

### Changed

- **Dialogs look like the rest of DuckTerm**: the background of the pages, a header, the content in its own boxes and the buttons apart at the bottom.
- **Closing several sessions lists them**, and marks those with a command still running.
- **A new drawing for the agents' safe mode.** With it on, `ls` goes through and `rm` stops at the shield; with it off, `rm` reaches the console. The shields of Permissions and of the agents' requests are redrawn too.

### Fixed

- Text no longer touches the borders of the tiles on the start page, of saved connections and of groups.
- Paths, commands and keys are back to a normal size: since 0.3.23 they were as large as titles.
- In Connections the search field is as tall as the buttons beside it.

[Download DuckTerm 0.3.25](https://github.com/Zaick99/DuckTerm/releases/tag/v0.3.25).

## [0.3.24] - 2027-01-02

### Changed

- **Settings and the start page are compact again.** Since 0.3.23 they filled the whole window: now they are a centred column, and the list of settings is as narrow as before. Order, colours, icons and text sizes do not change.
- On the start page the address and the protocol of a connection are on two lines. An address typed in the search has a wider tile, so you can read which machine you are about to open.

### Fixed

- **Updates no longer stop with `http status: 403`.** DuckTerm asked the GitHub API for the latest version, which allows 60 requests an hour for a whole network. It now reads it from the releases page. The signature and checksum checks are the same.
- In a narrow window the % of the window transparency is after the number.

[Download DuckTerm 0.3.24](https://github.com/Zaick99/DuckTerm/releases/tag/v0.3.24).

## [0.3.23] - 2027-01-02

### Changed

- **Connections come first.** On the start page saved connections are above the local shells and the AI agents. The first start asks how to protect your data.
- **One accent colour.** Gradients and coloured cards are gone; secondary information is dimmer. Connection icons stay the ones you choose, and warnings and terminal colours do not change.
- **Everything on an 8-point grid**: start page, Settings, menus and dialogs, with 24-point side margins and 48-point rows in lists and menus. The start page uses the whole width of the window.
- **Four text sizes instead of eighteen** in the interface: 13, 17, 28 and 72 points, regular and semibold. The terminal font and its size are still yours.
- Running a command on several machines shows their number first, as the largest thing in the dialog.

### Fixed

- Search no longer says *No results* above a matching shell, group or agent.
- On Linux, `zbus` 5.19.3 fixes a deadlock in D-Bus calls (RUSTSEC-2026-0752).

[Download DuckTerm 0.3.23](https://github.com/Zaick99/DuckTerm/releases/tag/v0.3.23).

## [0.3.22] - 2026-12-31

### Added

- **Android: Update installs the new version.** It downloads the APK, checks its signature and SHA-256, and installs it over the app, keeping connections and vault. The first time Android asks to allow it. Until now the button opened the download page.

### Changed

- **Commands to confirm are shown as code**, in a box of their own with light colours, in groups, agent requests and pastes.
- **The common shell has the same buttons and menus as the rest.** Batches and procedures open in a dialog; the step to confirm stays above the answers.
- **The first start is a choice**: create a vault, import from PuTTY, OpenSSH and other programs, import a backup, or try a private session.
- **More from the keyboard**: connections page, split, next pane, files and settings each have a shortcut, listed in Settings under keyboard and clipboard.
- **Group results count the exit codes** that shells report; what is not reported stays *not verified*. The guide has the line to add on your servers.
- **Agent activity log** in Settings › Permissions: who, where, what and how it went. Never the commands or the answers.
- Connections show user, port, group and environment everywhere, so that similar machines are not confused.
- `~/.ssh/known_hosts` is read: known servers are not asked again, revoked keys are refused, host certificates are checked.
- Desktop builds expose the interface and the visible text of the active console to screen readers. Not yet tried with real ones.
- **Enter in the search opens only what is certain**: a full name, a full address or the only match. With more results it moves to the first one, and a second Enter opens it. A host that is not saved can always be reached with **Connect to…**.
- **An agent can be given only the consoles of now.** The question has a switch for connections added later, on as before. When one joins a group an agent already uses, its console says so.
- An import that succeeds only in part says which part failed and can retry just that.
- **Panes on a phone follow the screen**: one below the other upright, side by side when turned. When they do not fit, as with the keyboard open, the one in use takes the whole screen and a row of names switches between them; closing the keyboard brings them all back. Tablets keep the grid of the computer.
- On a phone the extra keys appear once, for the active console, instead of in every pane. Pane headers have a button to enlarge, and the lines between panes a handle.
- On a phone groups open in one tab, if **Open groups as a grid** is on.

### Fixed

- **Risky commands are recognised inside others**: `bash -c "rm …"`, `find … -delete`, `xargs rm`, `systemctl stop` and many more, also on network devices.
- **A private key kept in a connection is never shown**: only its type and fingerprint.
- Find starts from the latest match, with no limit at 9999, and treats composed and decomposed accents alike.
- Combining accents are drawn: `città` written by macOS is no longer `citta`.
- SSH with **Auto**: a default key with a passphrase asks for it instead of being skipped in silence.
- Long titles in Settings no longer leave the menu, in French in particular.
- **Changing the vault password never drops the previous key while a file still needs it.** If the folder of the console text could not be read at that moment, that text could no longer be opened.
- **Stop on a transfer says what really happened.** A file being put in place, or originals being removed, are carried to the end and shown as such; before, it said Stopped while they went on.
- **Tabs that cannot be saved or read are told**, and the previous good save is reopened instead of starting empty.
- **An update that fails says so.** On Windows and with the Linux archive, if the new version ends with an error right after **Restart now**, the previous one comes back and does not install that version again by itself.
- Serial: a port held by flow control can always be closed, and a failed write shows its cause.
- On a phone, dialogs taller than the screen scroll to their buttons, and the name of the active console stays visible with little room.
- On Android, if you open something while an update downloads, DuckTerm asks again before installing.
- On a phone, in a narrow pane of the common shell, the menu at the end of its bar was cut off.
- When a check for updates fails, for instance with no network, it is tried again after 15 minutes instead of the next day.

[Download DuckTerm 0.3.22](https://github.com/Zaick99/DuckTerm/releases/tag/v0.3.22).

## [0.3.21] - 2026-12-30

### Added

- **Drag local shells, agents and whole groups from the start page**, as with connections: to either side, onto a group, onto a tab or into the bar. A group dropped on another one opens its connections there, for now; dropped on a single console, it takes that console in.

### Changed

- **The file panel looks like the settings**: rounded panels, framed buttons and fields.
- **The tabs at the top match the rest**: the open one fades into the chosen color, with a line below, and so do the tabs of the file panel.
- **Files and folders have real drawings**: yellow folders and white sheets marked by type. With large icons, name and size are below and the chosen ones are filled; hovering shows the full name and the date.

### Fixed

- With large icons, files and folders are all the same distance apart.

[Download DuckTerm 0.3.21](https://github.com/Zaick99/DuckTerm/releases/tag/v0.3.21).

## [0.3.20] - 2026-12-30

### Security

- Turning off **Safe mode** or the confirmation of agents' risky commands is recorded in the vault. A program that rewrites the preferences file can no longer disarm them: DuckTerm turns them back on and says so. If you had turned one off before this version, turn it off again.
- Importing a configuration lists the commands and agent variables that would act on this computer, and leaves them out unless you tick them.
- An imported connection no longer inherits the password of a group that was already here.
- Holding Ctrl (⌘ on macOS) over a link shows the server it really opens.
- **Linux:** other programs of the same user cannot read DuckTerm's memory, and it leaves no core dump.
- **Android 13 and later:** the recent apps screen no longer shows the console.
- Every pull request checks the dependencies against known vulnerabilities; the build actions are pinned to an exact revision and keep no token.

### Added

- **Drag a connection on the start page** to either side to open it on its own, or onto a group to open it there.
- **Safe mode for agents** in the shield menu and in **Settings › Permissions**, on by default. Turned off, agents use their group with no permission or confirmation, risky commands included. Read-only and forbidden groups keep their rule.
- **Large icons** in the file panel, with name and date below and the size in the corner.
- **Make orchestrator**, in the right click on an agent: it can give tasks to the other agents of its group, wait for them and read their answers. One per group.
- **Hold a tab over another tab** to make a group of the two.

### Changed

- **Notices, questions and confirmations** have a drawing and a heading. **Import** is in two steps: drop the file and type the password, then check what arrives, with **Back** to change it.
- Groups open the common shell on their own only from two connections onward, agents not counted. Agent tabs start unchecked among its recipients and can be ticked one by one.
- Agents no longer see the tabs of the other agents in their group, unless they are the orchestrator.
- The tab of a group lights up while you drag, takes the tab from anywhere on its name and holds it until you move well away.
- **New connection** is at the top of the start page. **Import** is only in **Settings**; **Try two local shells** and the hint about groups are gone.
- The file panel offers this computer and the machine of the tab; other machines only when they are in the same group.
- File sizes are in KB, MB and GB of 1024, as in Windows.
- The water drop in **Appearance** is redrawn and falls.

### Fixed

- **Local startup and closing scripts** run whatever the prompt ends with. They waited for a sign such as `$`, `%` or `❯`, so a prompt ending with the path, as some Starship themes have, never got them. If a script still cannot start, the console says so. On macOS closing scripts now work without shell integration marks.
- **Android, iOS:** touching Ctrl or any key of the bar no longer closes and reopens the keyboard, nor does a program that hides the cursor.
- Favourite folders added in two windows are both kept.
- A question about a host key no longer outlives its closed session.
- With a group open, the first drag of another tab was lost.
- Typing while an agent's question is open no longer reaches the console below with letters missing.

[Download DuckTerm 0.3.20](https://github.com/Zaick99/DuckTerm/releases/tag/v0.3.20).

## [0.3.19] - 2026-12-30

### Added

- **Settings › Permissions**: turn off the confirmation of risky commands, separately for the ones you send to a group and the ones agents send; see which agents have access now and revoke it; choose what agents can do, group by group. The question itself also has **Don't ask again**.
- **Settings › Appearance** previews the terminal with the chosen colors and text size. **Keyboard and clipboard** lists the shortcuts. **Information** can reset the preferences.
- Leaving a saved connection with changes asks whether to keep editing, discard or save.

### Changed

- **An agent asks once per group.** The question appears when its tab joins the group and covers every action and connection there, for 5, 15, 30 or 60 minutes or while the tab stays. Reconnecting or adding a connection does not ask again. Revoking, moving the tab out or locking the vault ends it.
- The connection form has a card that fills in as you type, sign-in methods as tiles, and the way to the server drawn in **Network**. **Back** is at the lower left, **Save** at the lower right with **Start** beside it.
- Technical terms stay in English in every language: Direct, Jump host, ProxyCommand, Key exchange, Ciphers, Keepalive, Baud rate and the like.
- Settings are regrouped: what sessions reopen and remember is under **Sessions**, agent keys are under **Permissions**, and **System** is part of **Information**.

### Fixed

- The privacy shield is as tall as the gear next to it, on the same line.

[Download DuckTerm 0.3.19](https://github.com/Zaick99/DuckTerm/releases/tag/v0.3.19).

## [0.3.18] - 2026-12-29

**A redesigned way to add and edit connections and groups, and right-click menus with the common actions on top.**

### Added

- **Settings › Connections** opens on the list of saved connections, two to a row. **New connection** starts the wizard, with a picture for each connection type.
- The wizard lets you choose between **Start now**, which saves nothing, and **Save and start…**, which asks for a name, an icon and a group first.
- **New group** asks for a name, a description and an icon. The connection form lists the groups you created, and can create one and come back.

### Changed

- Right-click menus have icons, shortcuts and a row of common actions at the top, such as Cut, Copy and Paste.
- The page that edits a connection is split into sections, and its buttons stay in view while you scroll.
- The private session panel uses animated selectors.
- Pages, menus, cards, buttons and switches are animated.
- **Esc** inside a connection or a group goes back one page before it closes Settings.

[Download DuckTerm 0.3.18](https://github.com/Zaick99/DuckTerm/releases/tag/v0.3.18).

## [0.3.17] - 2026-12-29

**Save a live connection without restarting it, and open files beside the terminal they belong to.**

### Added

- A three-step connection wizard with a review before saving. For local sessions, pick a detected shell or enter a path or command under **Other**.
- Right-click a session tab or pane header to save its connection. The terminal stays open while you review it.
- An optional exit script and a **Stop** action. DuckTerm sends Ctrl+C and waits for a new prompt before sending script lines. If it cannot recognize the prompt, it skips the script and disconnects. Remote shells require OSC 133 prompt markers.
- Agent permission for one action, 1, 5, 15 or 60 minutes, or until the group closes or access is revoked. New hosts require approval. Group policy can limit the choices.

### Changed

- In a split view, each terminal has a folder button next to its close button. Click again to close just that file browser. A single terminal keeps its folder in the top bar.
- Settings open on Appearance, with the logo above the sidebar. Choose from nine accent colors for the interface and icons. Orange remains the default.
- The private session button is a circle. It becomes a filled shield when the active terminal is private, and an outlined one when only new sessions will be. The choice for new sessions is remembered after a restart.
- New installations show a context menu on right-click; quick paste remains an option.

### Fixed

- Copy and paste with Ctrl+C and Ctrl+V on Windows and Linux, or Command+C and Command+V on macOS. Without a selection, Ctrl+C still interrupts the running program.
- Interactive shells no longer start with a stray blank line before the first prompt.
- The prompt stays in view while you change the window height. It used to disappear below the edge until you stopped dragging.
- In the file explorer, checkboxes add and remove one file at a time. Clicking a name keeps only that file selected, and clicking empty space clears the selection.

[Download DuckTerm 0.3.17](https://github.com/Zaick99/DuckTerm/releases/tag/v0.3.17).

## [0.3.16] - 2026-12-29

**Run a command on one machine first, compare the answers and decide whether to continue with the next batch.**

> [Download DuckTerm 0.3.16](https://github.com/Zaick99/DuckTerm/releases/tag/v0.3.16). Android uses a new signing key; read the [migration guide](docs/android-migration.md) before upgrading.

### Added

- **Try two local shells** from the new tab page, or pick saved connections by tag and environment.
  Preview the list before opening a temporary group.
- **Start a saved local terminal with a script**, just as you can with a remote connection.
- **Run in batches**, starting with one machine. Set a check before and after the change, and review each step.
  An uncertain result stops the procedure before the next batch.
- **Compare answers literally, as a table or by key and value.** Switching views does not run the command again.
- **Private sessions** keep console text and commands out of DuckTerm’s history. The shell can still keep its own history.

### Changed

- **Output and exit status are shown separately.** A line of text alone no longer counts as success.
- **Import from OpenSSH** reads local includes under `~/.ssh` and lists rules it could not import.
- **Review the full command** before letting an agent send it, or ask for a proposal without sending anything.

### Fixed

- **A reply in a group goes only to the machines waiting for it.** If the recipients change, the reply stays in the input box.
- **One click in the file explorer selects the file for Ctrl+C**, even after working in the other pane.
- **A failed check on the server no longer authorizes an automatic save.** The local edit remains available.

## [0.3.15] - 2026-12-28

**Files of a server open in your own programs and save back by themselves, and copy and paste reaches the desktop.**

### Added

- **Open a file of a server with a double click**, or with **Open** in its right click, in the explorer and on the names printed by
  `ls`. It opens with the program your system gives it, a plain text in the notepad, and every time you save it goes back to the
  server. If it changed there in the meantime you are asked. Scripts open as text, programs are only downloaded.
- **Copy on a server, paste on the desktop.** Ctrl+C in the explorer puts the files themselves on the clipboard, ready for any program.
- **New file, Duplicate and the size of a folder** in the menus of the explorer.

### Changed

- **Del deletes the picked files at once**, with six seconds to undo. On this computer they go to the trash. Shift+Del deletes for
  good, after asking.
- **Right click in a console copies the selected text**; with nothing selected it pastes, or shows the menu of the file under it.
- **When the vault locks** can be chosen with the vault closed too: when DuckTerm closes, when the computer restarts, after some
  minutes, or never.

### Fixed

- **A click beside the list in the page of the +** could close DuckTerm. It goes back to the last tab, as it should.
- **Files dragged out of the window** no longer jump at the edge: the label keeps its place beside the pointer all the way.

## [0.3.14] - 2026-12-28

**A real file explorer beside the terminal, a vault that stays open as long as you choose, and Hermes finding its consoles by itself.**

### Added

- **A real file explorer beside the terminal**, in place of the simple list. Folders open in tabs; drag a tab to an edge and the
  panel splits in two, side by side or one above the other, each on the machine you want: this computer, the server, another
  server. Files go across by dragging, and the label at the pointer says whether they will be moved or copied.
- **Pick files the way you expect**: a rectangle drawn on empty space, checkboxes, Shift and Ctrl. Columns for date, size and
  permissions, each one sorts. Back, forward, up, a path made of folders to click or drop on, favourites and recent folders.
- **Type to filter, or search the subfolders too**, with what you typed lit up in the names.
- **Look inside without opening**: text with line numbers, pictures, the contents of a folder, on servers as well.
- **Rename many files at once**, with a number, a date or a part replaced, and the new names shown in the list before you confirm.
- **Copy, cut, paste and undo** for files, also between machines and with the other programs of this computer; **open a console
  here** from any folder.
- **Choose when the vault asks for the password**: after some minutes, every time DuckTerm starts, when the computer restarts, or
  never. The key is kept by the system — DPAPI, Keychain, Secret Service — and never written in the clear; closing the vault
  by hand always takes it away.
- **PowerShell says its version** where you choose the shell: `PowerShell 7.5.4`, `Windows PowerShell 5.1`.

### Changed

- **The drop of water falls when you choose what to open**, no longer on the `+`.

### Fixed

- **Hermes 1.0 finds the consoles of its group**: it now runs one engine for all its windows, so DuckTerm could not tell which tab
  was asking and offered no tools. Each tab now has a code of its own that Hermes passes along; two Hermes in two groups stay apart.
- **Hermes knows where it is running**: it is told that the tabs next to it are live sessions and which tools reach them, instead of
  looking for SSH keys by itself. Your own `agent.system_prompt` is kept.
- **An old or switched-off link repairs itself** the next time Hermes starts from DuckTerm, with nothing to confirm.

## [0.3.13] - 2026-12-28

**Tunnels on open sessions, groups with their own settings, AI agents that work on the consoles of a group, and the whole
configuration in one encrypted file.**

### Added

- **Tunnels while you work**: right click on the tab of an SSH session, **Tunnels**. Local, remote and SOCKS5, opened and closed
  on the fly, with who is using them; a click keeps them in the saved connection.
- **A page for each group**: its connections, its icon, and settings that apply to all of them — user, key, proxy, script,
  algorithms, tunnels.
- **AI agents in a group.** Claude Code, Codex, Gemini, Hermes, OpenCode or Goose, dropped on a group, can read its consoles and
  run commands in them: nothing to configure, only with your permission, and in plain sight. The common shell stays yours, and
  out of the group the access ends.
- **Export and import** of connections, groups, passwords, keys and preferences, in one file that only the vault password opens.
- **SOCKS5 and HTTP proxies, proxy commands and X11 forwarding.**
- **Login scripts**, typed as soon as the shell is ready.
- **Ciphers, key exchange, integrity, server keys and compression**, to choose one by one.
- **More for each session**: clear the screen after signing in, hide the banner, one connection for several tabs, go back to the
  same folder, how long to wait and when to give up, terminal name, environment variables.
- **The import from OpenSSH** also brings `ProxyCommand`, `ForwardX11`, `ForwardAgent`, `Ciphers`, `SetEnv` and other options.
- **Resize in two directions at once**, from the point where the lines between the panes cross.

### Changed

- **A pane that can shrink no more pushes the next one**, and goes back to its place if you turn back. **Esc** undoes the resizing.
- **What you drag out of the window stays on the pointer**, with its icon, all the way to the desktop.
- **PowerShell tabs have a name instead of a path**: PowerShell 7, PowerShell Preview or Windows PowerShell.

### Fixed

- **A quick pull no longer misses**: a tab, a pane, a file or a line is taken even when you press and pull in one flick.
- **Local shells start on the first line**, with no empty row above the first prompt: PowerShell, bash, zsh and fish.
- **Two tabs on one connection keep their own folder**, on macOS servers too: a file could go to the folder of the other tab.

## [0.3.12] - 2026-12-27

**An installer for Windows, a window of its own for the Mac download, and a first version for iPhone and iPad.**

### Added

- **An installer for Windows**: `DuckTerm-Setup.exe`, for your user only and with no administrator password. It adds DuckTerm to the
  Start menu, to the desktop if you want, and to the list of installed apps, from where it is removed. Connections and vault stay.
  `/S` installs without a window. The portable `DuckTerm.exe` is still there.
- **iPhone and iPad** (iOS 15+): an unsigned `.ipa`, to be signed with your own Apple ID by a tool such as AltStore or Sideloadly.
  SSH, Telnet and raw TCP; iOS allows neither a local shell nor serial ports, and closes connections left in the background.
- **107 more tab icons**, for languages and frameworks: Angular, React, Vue, TypeScript, Java, Kotlin, Spring, Laravel and more.

### Changed

- **The macOS disk image opens on a window drawn for DuckTerm**, with the arrow that shows where to drag the app.

## [0.3.11] - 2026-12-27

**The common shell says at a glance where a command worked, where it did not, and why.**

### Changed

- **Every command of a group shows its outcome.** The command turns green with a tick when it worked everywhere, red with a cross
  when at least one machine had a problem; the line below counts the machines that succeeded and those with errors.
- **Commands that do something take one line per machine**: `apt`, `dnf`, `systemctl`, `docker`, `git pull`, `write memory` and
  many more show how they ended, such as `12 upgraded, 0 newly installed`. A click on the tick opens the log.
- **An error is one red line with the message that explains it.** The arrow opens the part of the log around it, with the errors
  highlighted, and from there the whole log.
- **More errors are recognised**: a full disk, a locked package manager, a name that does not resolve, a service that does not
  start, a read-only file system. An error written inside a file or a log you are reading no longer counts as one.

### Added

- **The usual commands, made easier to read.** Ports, addresses and services get a green or red dot, and what is not in use is
  folded into one line that opens with a click:
  - **Linux and Proxmox**: `ip a`, `ifconfig`, `df`, `lsblk`, `ss`, `ping`, `systemctl status`, `docker ps`, `qm list`, `pct list`,
    `pvesm status`, `kubectl get`, `zpool list`, `virsh list`, `nmcli device`. Windows: `ipconfig`.
  - **Cisco, Aruba, HP**: interfaces, VLANs, MAC table, LLDP and CDP neighbours, PoE, port channels, routes, BGP, OSPF, version.
  - **UniFi**: `swctrl port show` and `swctrl mac show`.
- The arrow beside the name shows the original answer, and **All** shows everything as it came. A format DuckTerm does not know
  is never touched.

DuckTerm reads the text of the answer, not the exit code: a command that fails without saying so counts as succeeded.

## [0.3.10] - 2026-12-27

**Files for every shell, from machine to machine, answers compared side by side, and a stronger vault.**

### Changed

- **DuckTerm no longer opens a shell by itself.** The tabs you left open come back; with none, you land on the page where you
  choose a shell, a group or a connection.
- **A click beside the page opened with `+`** closes it like Esc, back to the tab you were on.
- **The search box of that page stays at the top** while the list scrolls under it.
- **Settings, redrawn.** They open on a page with the logo, the version and the author. Every section has its own colour
  picture, at the top and in the list on the left; the keys are drawn as keys, and small drawings show what a switch does.
- **The vault and update pages say how things stand**: on disk and in memory, what the vault protects and what it does not,
  which version is ready, how an update is checked and installed.
- **The name DuckTerm** has the letters of its logo on the unlock and on the information page.
- **Find is a small field over the text**: every match is highlighted as you type, with the count and the places along the edge.
  The session no longer changes size.
- **The start page marks what Enter will open**, and the arrows move over the tiles.
- **Menus, switches, lists and choices share one look**: one orange tick, a thinner arrow, softer motion, and an answer to the
  pointer everywhere.
- **The unlock page stays still** while it opens the vault; a wrong password shakes the field and goes away as you type.
- **Copies in progress** show the total size, slide in and fade out, and in a group no longer cover the buttons of its bar.
- The faintest text is stronger in both themes, and stronger still with a see-through window.
- **The machines of the common shell** line up in columns, with their state on the left.

### Added

- **The file panel works for the local shell too** (bash, zsh, fish, PowerShell, cmd): it opens on the folder the shell is in and
  follows every `cd`. Double click opens a file, dragging moves it, onto an SSH session it uploads.
- **Move… in the file panel**: walk to the right folder, then **Move here** or **Cancel**.
- **Move files from one machine to another by dragging them** between two sessions: DuckTerm asks whether to move or to copy. The
  original goes only once the copy is complete, and only if it has not changed meanwhile.
- **`clear` erases, `clean` scrolls up.** In every console, the common one included, `clear` leaves nothing behind, not even
  above; `clean` empties the screen and keeps what was there one scroll away. With `all`, from the common shell, on every machine.
- **Compare, in the common shell**: equal answers are shown once, with the names of the machines that gave them; of the others you
  see only the lines that change.
- **A command that ran for ten seconds or more marks its tab** when it ends while you look elsewhere: a tick, or a red mark when
  its last lines tell of an error. The pointer on the tab says which command and how long it took.
- **The start page shows the machines and groups you used last**, once many are saved.
- **Save connection…**, in the right click on a tab, keeps a connection opened on the fly.
- **The vault can lock by itself** after 5 to 60 minutes without touching DuckTerm: **Settings › Vault**.
- **Right click on a name printed by `ls`** and choose **Download**: the file, or the folder with all its content, goes to your
  downloads folder. With several names selected it takes them all. Elsewhere the right click pastes as before.
- **Drop a console onto another one and they become a group**, with its common shell already below. When only one console is
  left, the common shell goes away and that console takes the whole tab.

### Security

- **Changing the password changes the keys too.** Someone holding an old copy of `key.duck` and the old password no longer opens
  what you save afterwards.
- **A vault, a history or a list of tabs made by others is refused**, even by someone who can write in the data folder.
- **Your vault moves to the new format the first time you open it.** DuckTerm 0.3.9 and earlier cannot open it after that.
- **Ready for signed updates.** Once the owner's key is in place, a version not signed with it will not be installed, and an old one
  cannot be passed off as new. It is not switched on yet: this version still checks the SHA-256 only.
- Ctrl+Z after locking the vault no longer brings the password back into its box.
- A password typed in the common shell while `sudo` stops waiting is thrown away: it used to become a command. It goes only to the
  machines that are asking for one.
- A server can no longer write the title of its login window: it could imitate the request for the vault password.
- The text of consoles saved before the vault existed is encrypted as soon as there is one.
- Pasting a single line copied with its line break no longer runs it: it waits for Enter.
- Login scripts stop waiting after three minutes, so a saved secret is not sent hours later to a text that looks like a request.
- A terminal title or clipboard sequence that never ends no longer fills the memory.
- The `.deb` is checked again by the administrator's process, on its own copy, before it is installed.
- On Windows, file names dropped into PowerShell or Git Bash are quoted so that nothing in them runs, and system programs and
  libraries are taken only from the Windows folder.
- Session logs and the data folder can be read only by you.

### Fixed

- **Selected text can be read** in the light theme and in every colour scheme.
- **Enter in the page opened with `+`** opens the shell or the group found, and never a saved address that only looks like the one
  typed.
- `user@host:port` typed in **Host** is divided by itself.
- A refused password says so in the window that asks again; a missing key file, or a public key given by mistake, is said in words.
- A new tab opens at the end, next to `+`; with many tabs the active one is whole again after the settings.
- A copy you stop says **Stopped**, in grey, and no longer shows the green tick of a finished one.
- Renaming a file no longer loses the keyboard to the console, and selects the name without its extension.
- Dragging the last tab no longer makes the `+` jump, dropping a tab or leaving the page opened with `+` no longer flickers.
- The notices DuckTerm writes in a console can be read on the light theme.
- In a narrow window, the way out of the settings no longer covers the description, nor the scroll bar the icons.
- On the phone, **Ctrl** and **Alt** can be read while held.
- Esc closes an open list in the settings before leaving them.
- A local shell that ends right away no longer looks open.
- The common shell lines up names with wide characters.
- In a narrow pane, the first half of a long prompt no longer ends up in the answers of the common shell.
- In a narrow pane, a folder path too long for one row was drawn in two sizes.

## [0.3.9] - 2026-12-27

**Saved connections behave, Esc takes you back, and 101 more icons.**

### Added

- **101 more tab icons**: game servers (Minecraft, Rust, ARK, Valheim, Palworld, Counter-Strike and their panels) and media tools
  (Prowlarr, Sonarr, Radarr, Byparr, qBittorrent, SABnzbd, Overseerr and the rest of the family).

### Changed

- **One local shell at start, or none.** DuckTerm opens an empty shell only when there is nothing else to show: not beside
  a shell that comes back, nor while the last tabs wait for the vault password.
- **Esc leaves the page opened with `+`** and goes back to the tab you were on.

### Fixed

- **The scroll bar of the saved connections has room of its own** and no longer covers names and switches.
- **Renaming a saved connection no longer leaves a copy** under the old name. Open tabs and the connections that jump
  through it follow the new one.
- **Testing a connection no longer piles up the list**, and a long result stays below the buttons.

## [0.3.8] - 2026-12-27

**Files move by dragging, dropped connections come back, and one page opens everything.**

### Added

- **DuckTerm picks up where you left it.** The tabs that were open come back, connected again and arranged as they were,
  groups included, with the text of their consoles. Closing a tab and opening that connection again shows its text
  too, until you type `clear` in that session. The text is encrypted with the vault, and two switches turn this off.
- **DuckTerm for phones.** On Android the settings and the connections are pages of their own with the back gesture, the
  keys a phone lacks fill two rows above the keyboard and repeat when held, a long press selects and offers Copy and
  Paste, two fingers change the size of the text, and the keyboard no longer covers the line you are typing.
- **Files, by dragging.** Drop or paste files and folders on an SSH session and they are uploaded to the folder the shell
  is in; on a group, to all of its machines. Press on a name printed by `ls` and pull it out of the window: a copy lands
  on your desktop, or on the machine of the pane you drop it on.
- **The files of the machine beside the terminal**, from the folder icon next to the wheel: browse, download, rename,
  move, delete.
- **A connection that drops comes back by itself**, in the same tab and with the text still there. Never after a
  refused login; a switch turns it off.
- **Record a session to a file**, as plain text, from the right click on its tab.
- **Import from PuTTY and Tabby** too, next to `~/.ssh/config`. Passwords are not imported.
- **SSH agent forwarding**, for each connection, off unless you ask for it.
- **Quick open.** The **+** opens a page with the shells of this computer, the groups and the saved
  connections, one click each. With the vault locked it shows the duck and asks for the password; the
  local shells open all the same.
- **Test a connection.** **Test**, under the fields or in the right click of the list, signs in, says how long it
  took and whether the key exchange is post-quantum, then closes. It runs nothing and
  types no password in clear; a host never seen shows its fingerprint and waits for you. **Test all** does the whole list and marks each connection.
- **A switch for every connection.** Off, it stays saved but its group opens without it.
- **Groups fold in the list** of the connections, and stay as you left them.
- **Between two panes.** Drop a tab on the line between two panes: in the middle it goes between them, towards the
  top above both, towards the bottom below both. The preview shows which.
- **64 more icons**, 536 in all: a section for artificial intelligence with Claude, Hermes, Gemini, Mistral and
  others next to Ollama and Anthropic, the makers of NAS, and generic ones for clusters, hypervisors, virtual machines, racks,
  NAS and SAN.

### Changed

- **A dragged tab is the tab itself**, stuck to the pointer where you took it and moving at once, while the others
  make room to show where it will land.
- **One field on top of the + page**: it filters as you type, and Enter opens the first match or connects to the
  `user@host` you wrote.
- **When the tabs are many the active one keeps its name** and the others share the space, before turning into icons.
- **Long lines wrap in the common console**, with the name of the machine on the first row.
- **Closing asks only when something would be lost**: a group of live sessions, or files still being copied.
- **Network errors in plain words**, and the search of the settings understands synonyms.
- **DuckTerm starts with a local shell**, not with the connection form.
- **Connections are added in Settings › Connections only**, with the list, the form and the switches in one place.
- **A tab dropped on the tab of a group goes inside it, just for now.** Taken out, it goes back to its own
  group. **Group**, in the right click on a tab, is what changes it for good, saved connection included.
- **The + is plain**, white on black or black on white like the wheel, right after the last tab. When the tabs
  are too many it moves next to the wheel, always in sight.
- **The wheel turns orange** while the settings are open, instead of getting a box around it.
- **The title of the active pane has no shade behind it**: only the outline tells which one it is.

### Fixed

- Two windows saving the vault together no longer overwrite each other's changes.
- A copy that is interrupted removes its unfinished files, never leaves a replaced file damaged, and goes on with
  the others when one fails.
- Narrowing a pane pushed its text out of sight although there was room below; dragging the border of the window left
  pieces of the prompt behind.
- The keyboard went nowhere after closing a menu or pressing a button of the bar: it now goes back to the console.
- After taking the common console out of the grid of a group, the × of some tabs no longer closed them.
- Submenus opened without the animation they close with.
- The slider of the window transparency could hardly be seen.
- On macOS the icon in the Dock was larger than the others.
- `user@host` typed in **Host** was saved as it was instead of being divided into user and host.

## [0.3.5] - 2026-12-27

**New settings, a window you can see through, and everything opens and closes with a short animation.**

### Added

- **Window transparency**, in **Settings › Appearance**, up to 50%: what is behind shows through the
  terminals and the pages, while the text and the bar at the top stay solid.
- **Animations.** Menus, dialogs, tabs, panes, settings and the passage from a tab to another open and
  close with a movement of 150 to 300 ms. Keyboard and mouse never wait for it.
- **Too many tabs shrink to their icons.** The one under the pointer widens and shows its name.
- **Reopen a console of a group.** Close one by mistake and **Reopen**, in the common console, lists it: a
  click brings it back, in the grid if the others are there.
- **Lend a connection to a group.** A right click on its tab, **Add just for now**: it takes the commands with the
  others until you close it, and the saved group stays as it is.
- **`clear all` in the console of a group** empties every console of the group too, leaving only the prompt.
  `clear` still empties only the common one. Nothing is sent to the machines.
- **A search in the settings.** Type a word, with or without accents: a click, or Enter, opens the section
  and points at the row. Ctrl+F, or ⌘F, goes to the box.

### Changed

- **The settings are divided in sections**, listed on the left with a coloured tile each; on the right the
  rows of the chosen one, in groups. The theme is chosen from three small pictures. They no longer take a
  tab: **Esc**, the button at the top right or any tab goes back to what was there.
- **The ☰ menu is gone.** Connections, groups and edit are sections of the settings; what concerns one tab
  or one group is also in the right click on its tab and on the title of its pane.
- **No duck in the bar.** The tabs start right away; the duck is on the first page of the settings.
- **Quieter tabs and panes.** The chosen tab has only its line and a light shade of its colour; the active
  pane only its outline. 3 px more between the bar and the panes.
- **A smaller duck in the icon of the app**, on every system.

## [0.3.0] - 2026-12-27

**DuckTerm speaks six languages, and its corners are only just rounded.**

### Added

- **The interface in English, Italian, Spanish, French, German and Portuguese.** It starts in the
  language of the system, or in English when that is another one. **Language**, in the settings,
  changes it at once, with nothing to reopen; the word "Language" stays readable whatever is chosen.
- `--help` and the messages of the sessions follow the same choice.

### Changed

- **Smaller corners.** Tabs, panes, buttons, fields and filters are only slightly rounded.
- **Cleaner titles on the panes.** No grey line: an orange one marks the active pane. Only a small
  **×** is left; enlarge, move to its own tab, group and icon are in the right click. A double click still enlarges.

## [0.2.1] - 2026-12-27

**Drag and see the result while you drag; tabs in the colour of their icon; the console of a group is just a console.**

### Added

- **A live preview while dragging.** The panes slide into the arrangement they will have, contents
  included, and the tabs open a gap where the one you carry will land. The sessions are resized once, when you let go.
- **Copia** starts a new connection from a saved one: same fields, new name, ready to change and save.
- **A `+` at the bottom of the saved connections** opens the empty form.
- **Resizing finds its place.** The line between two panes stops by itself halfway between them, or in
  line with the others, and says so; keep pulling to go past.
- **An icon for every group**, from **☰ › Gruppi**, or a right click on its tab or on its name in the
  saved connections. Without one it takes the icon most of its machines have.

### Changed

- **The console of a group ends with its prompt.** No box, no line and no **Esegui**: type at the
  bottom, next to the last answer, and press Enter. Ctrl+C stops the machines still at work.
- **Filters in one thin row.** **Riscontri**, **Tutte** and **Errori** with their counts, and a list to
  choose which machines receive the command, in place of a row of labels.
- **Tabs carry the name of their group**, its icon, and a shade in the main colour of that icon.
- **Rounder.** Tabs, panes, their buttons and the state marks, with some room between the panes.
- **The sounds are drops of water**, only when a tab opens and when a connection succeeds.
- The logo and the buttons keep a little more distance from the buttons of the window.
- **The duck alone, and larger**, in the bar: white on black, black on white, with its orange eye.
- **A smaller settings wheel.**
- **Menus in one piece.** Sections open inside the menu instead of beside it, and every menu has the same width and rows.

## [0.2.0] - 2026-12-26

**A new look, black or white and little else: one thin bar, files with their icons, rounded buttons, soft sounds, and it updates itself.**

### Added

- **Files with their icons.** In the shells of this computer the folder stands in small above an orange
  `❯`, and `ls` draws an icon for every file. Your own configuration is never modified, and **Prompt e
  file con le icone** turns it off. On Windows only the prompt changes.
- **Symbols built in.** The prompts and the `eza` of a remote server show their icons too, with no
  font to install.
- **Automatic updates.** Once a day DuckTerm asks GitHub for a newer version, downloads it, checks its
  SHA-256 and installs it when you close the window, or at once with **Aggiorna**. The `.deb` asks
  for the administrator password; on Android the button opens the download page. **Aggiornamenti
  automatici** turns it off.
- **Save while you connect.** **Salva la connessione con le credenziali**, next to **Apri**, keeps the
  connection and its password in the encrypted vault in one step. Telnet, serial and TCP have user
  and password too, typed when the device asks for them, once only.
- **472 icons instead of 240**: Zabbix, NetBird, Pangolin, Nagios, Wazuh, Aruba, Meraki, Entra ID, Exchange,
  Keycloak, GLPI and many more, in sections by use.
- **The window comes back as you left it**: size, position and maximized state.
- **`clear` in the console of a group** empties its output, without sending anything to the machines.
- **Soft sounds.** A light tap on clicks, and when a tab opens, closes or connects; typing stays
  silent. **Suoni** turns them off.

### Changed

- **One bar, part of the window.** The title bar of the system and the bar at the bottom are gone: the
  logo on the left, tabs and groups, then the menu **☰**, the orange **+** and the settings, next to the
  buttons of the window. Its empty part moves the window. **Nuova connessione** is no longer a tab. The state of a session and its encryption are in the tip of its tab, and
  **Scambio classico** appears in the bar when an SSH connection is not post-quantum.
- **Pure black, or white.** No blue in the background, rounded buttons, the dark theme by default.
- **The same fonts on every system.** Special Gothic for the interface, Martian Mono, with a real
  bold, for the terminal.
- **A new logo.** One colour, with an orange eye.

## [0.1.0] - 2026-12-26

**The first release: a fast terminal with groups, panes to drag and a post-quantum vault, for Windows, macOS, Linux and Android.**

### Added

- **Split by dragging.** Tabs and panes are reordered, split, swapped, resized, enlarged and
  detached with the mouse alone; the destination lights up before the drop.
- **Groups of shells.** One command runs on every machine of a group and the common shell shows
  only the ones with a match; pagers go on by themselves and dangerous commands ask first.
- **Ten consoles on one screen.** Opening a group lays all its machines out in a grid above the common
  shell, and one command runs on all of them; **Solo errori** gathers their error lines.
- **One plain console for the answers.** Every line starts with the name of the machine that wrote it.
- **Colours for what matters.** IP and MAC addresses, interfaces, paths and outcomes stand out on
  any device, with nothing to install there.
- **Suggestions from your own commands.** They appear while typing, the right arrow accepts, and they are
  stored encrypted.
- **One page for the settings.** The wheel at the bottom left opens it; the bar at the top is only for tabs and
  groups.
- **Disconnect and reconnect a group.** **Disconnetti** closes every session and keeps the tabs,
  **Ricollega** opens them again with one click.
- **SSH, Telnet, TCP, serial and local shells.** Keys, agent, jump hosts, port forwarding, login
  scripts, import from `~/.ssh/config`. No serial ports on Android.
- **A post-quantum vault.** Connections and passwords are encrypted with ML-KEM-1024 and X25519
  together, behind one password (Argon2id); SSH prefers a post-quantum key exchange.
- **240 icons for tabs.** Operating systems, network brands and applications, with a search.
- **Light and dark, squared.** The theme follows the system; the terminal has the colour schemes
  of Tabby.

[0.2.0]: https://github.com/Zaick99/DuckTerm/releases/tag/v0.2.0
[0.1.0]: https://github.com/Zaick99/DuckTerm/releases/tag/v0.1.0
