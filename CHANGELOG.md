# DuckTerm Changelog

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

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
