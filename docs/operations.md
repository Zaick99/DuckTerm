# DuckTerm — field guide / guida operativa

[English](#english) · [Italiano](#italiano) · [Mobile checks / prove mobili](#mobile)

## Accessibility checks / Verifiche di accessibilità

Desktop builds enable AccessKit. The keyboard regression test covers opening a pane, changing focus, returning to the picker and not acting behind a modal dialog. This does not substitute for checking Orca, NVDA and VoiceOver with real devices. Test the connection picker, private-key editor, dialogs and terminal output independently; never use production secrets in recordings.

## Coverage / copertura

**T** tested here / provato qui (Linux, local fixture only). **E** experimental or not verified on this platform / sperimentale o non verificato su questo sistema. **—** unavailable in this UI / assente in questa interfaccia. A test of one path says nothing about other paths. Una prova non certifica l’intera funzione.

| Function / funzione | Linux | Windows | macOS | Android | iOS |
|---|---|---|---|---|---|
| SSH: reject unknown host / rifiuto host sconosciuto | T | E | E | E | E |
| SSH login, Telnet, TCP | E | E | E | E | E |
| CLI: empty profile, local tab and restore / profilo vuoto, scheda locale e ripristino | T | E | E | — | — |
| Local shell / shell locale | E | E | E | E (app sandbox) | — |
| Serial / seriale | E | E | E | — | — |
| Vault export/import / migrazione | E | E | E | E | E |
| Group console / console di gruppo | E | E | E | E | E |
| Desktop explorer and external editor / esplora file e editor esterno desktop | E | E | E | — | — |
| Start local agents from + / avvio agenti locali da + | E | E | E | — | — |
| Device keyboard and resume / tastiera e ripresa su dispositivo | — | — | — | E | E |

Linux CLI: `xvfb-run -a python3 scripts/quality_cli.py target/debug/DuckTerm` checks the saved tab list, not the pixels / verifica le schede salvate, non i pixel. SSH evidence / prova: `cargo test --locked --test ssh common::refusing_unknown_host_ends_handshake -- --show-output` with / con `DUCKTERM_REQUIRE_SSHD=1`. The [release notes](release-notes/0.3.15.md) report emulator/simulator trials, not physical devices. Le prove storiche su emulatore/simulatore non certificano telefoni reali. `--features phone` tests desktop layout, not native input.

### Package signatures / firme dei pacchetti

| Package | Pipeline policy / regola della pipeline |
|---|---|
| Windows EXE | No Authenticode / nessuna firma Authenticode |
| macOS DMG | Developer ID and notarization only with Apple configuration; otherwise ad-hoc app signature / Developer ID e notarizzazione solo con configurazione Apple, altrimenti firma ad hoc dell’app |
| Linux DEB, tar.gz | No individual package signature / nessuna firma individuale |
| Android APK | Production certificate checked against a separate fingerprint; preview key temporary / certificato verificato con impronta separata, chiave temporanea per anteprima |
| iOS IPA | Unsigned; installer must sign / senza firma, da firmare all’installazione |

This describes build rules, not a verification of any downloaded release. A signed checksum list does not confer platform certification. Verify its detached signature with an independently trusted key before comparing hashes. Queste regole non certificano i download esistenti. Verificare [la firma del manifesto](signing.md) con una chiave fidata indipendente prima di confrontare le impronte; non sostituisce le firme di piattaforma.

## English

Desktop exercises, not verified end-to-end on any OS. Start **each** in a new OS test account with no DuckTerm data. Never erase an existing profile. Use disposable lab systems and fictional data. **SSH setup** below means step 1.

1. **First connection.** Start `DuckTerm` with no arguments: expect the chooser, not a shell. Under **Settings → Connections → New connection → SSH** enter your lab host, port and test user. Compare the fingerprint with the administrator’s independent record; cancel on mismatch. Save as `lab-a`, open from **+**, run `hostname` and check the lab name. `DuckTerm --local` explicitly requests a local shell. Reopening eligible tabs can reconnect and show saved text, not revive a process or prove its last exit status.
2. **Group.** Open two POSIX lab shells from **+** and drag one tab onto the other. In the common shell run `echo lab-check`. Inspect each pane for `lab-check`. A prompt or `[done]` only suggests completion; even a reported exit marker can be forged. Check the result independently. A timeout does not cancel a command.
3. **Migration.** Create a test vault, complete SSH setup, then **Settings → Vault → Export**. Keep the `.duckterm` file outside the app. In another empty test account import it with the export-time password. Check `lab-a`, reconnect and verify `hostname` before retiring the source. Never uninstall Android as an upgrade workaround; see [migration](android-migration.md).
4. **Draft.** Complete SSH setup. Create a disposable text file on the lab host and open it in the external editor from the file explorer. Change its length on the server first, then save different text in the editor. On conflict choose **S** and an unused absolute local path. Compare the two files: the local draft should contain the editor text, the server file the other edit. Size and time checks can miss changes. Treat drafts as sensitive; restart does not upload them.
5. **Agent.** Create and unlock a test vault. Make a group with two disposable shells, print `lab-check`, select read-only access under **Settings → Groups**, and drag an installed offline agent from **+** into the group. Ask for the marker, then request `echo write-test` through the group tool. Check that the marker can be read but no write reaches either shell. Block the agent on its tab. This controls the DuckTerm bridge, not the agent’s own OS access. Never expose real terminal history.

## Italiano

Esercizi desktop, non validati da inizio a fine su alcun sistema. Iniziare **ogni prova** in un nuovo account di test senza dati DuckTerm. Non cancellare un profilo esistente. Usare solo macchine di laboratorio e dati fittizi. «Configura SSH» rimanda al punto 1.

1. **Prima connessione.** Avvia `DuckTerm` senza argomenti: compare la pagina di scelta, non una shell. In **Impostazioni → Connessioni → Nuova connessione → SSH** inserisci host, porta e utente del laboratorio. Confronta l’impronta con quella ricevuta dall’amministratore per un altro canale; se differisce, annulla. Salva come `lab-a`, apri da **+**, esegui `hostname` e verifica il nome. `DuckTerm --local` apre esplicitamente una shell locale. Il ripristino può riconnettere le schede ammesse e mostrare testo salvato, non recupera il processo o il suo esito.
2. **Gruppo.** Apri due shell POSIX di prova da **+**, trascina una scheda sull’altra e digita `echo lab-check` nella console comune. Verifica `lab-check` in entrambi i riquadri. Il prompt e `[done]` non provano il successo; anche un marcatore di uscita può essere simulato. Controlla l’effetto separatamente. Una scadenza non arresta il comando.
3. **Migrazione.** Crea una cassaforte di prova, configura SSH ed esegui **Impostazioni → Cassaforte → Esporta**. Conserva il file `.duckterm` fuori dall’app. Importalo in un altro account vuoto con la password usata all’esportazione. Prima di abbandonare l’originale verifica `lab-a`, riconnettiti e controlla `hostname`. Non disinstallare Android per forzare l’aggiornamento: [migrazione](android-migration.md).
4. **Bozza.** Configura SSH. Crea un file di testo temporaneo sul server e aprilo dall’esplora file nell’editor esterno. Cambiane prima la lunghezza sul server, poi salva un testo diverso nell’editor. Al conflitto scegli **S** e un percorso locale assoluto libero. Controlla che la bozza contenga il testo dell’editor e che sul server resti l’altra modifica. Dimensione e data non rilevano ogni conflitto. Proteggi le bozze: il riavvio non le invia.
5. **Agente.** Crea e sblocca una cassaforte di prova. Raggruppa due shell di laboratorio, stampa `lab-check`, scegli la sola lettura in **Impostazioni → Gruppi** e trascina nel gruppo un agente locale offline da **+**. Chiedi il testo visualizzato, poi `echo write-test` tramite lo strumento del gruppo. Verifica che legga il testo ma non scriva in nessuna shell. Bloccalo dalla scheda. Questo limita il ponte DuckTerm, non i permessi del programma sul computer. Non esporre cronologie reali.

## Mobile

**Before promotion / prima della promozione:** test the exact candidate on at least one physical Android device and one iPhone or iPad. Record commit, package hash before any re-signing, model, OS, keyboard layout, tester and date. Require a pass in every cell; missing evidence means **do not sign off**. Provare il candidato su almeno un dispositivo fisico per sistema, registrando commit, impronta prima di eventuale rifirma, modello, sistema, tastiera, responsabile e data. Senza prove complete **non approvare**. Manual gate, not enforced by Actions / controllo manuale, non imposto da Actions.

| Device / dispositivo | Virtual keyboard | Physical keyboard | Rotation | Background → foreground |
|---|---|---|---|---|
| Android | NOT RUN | NOT RUN | NOT RUN | NOT RUN |
| iOS | NOT RUN | NOT RUN | NOT RUN | NOT RUN |

Use a disposable raw TCP echo console. For both keyboards type `asd`, Backspace, Return; expect hex `61 73 64 7f 0d`. Rotate twice and verify prompt and input remain visible. Switch apps, return and type `a`; check `61` exactly once and note any reconnect. Usare una console TCP di prova: per entrambe le tastiere inviare `asd`, Cancella indietro, Invio e verificare i byte sopra. Ruotare due volte controllando prompt e input, cambiare app, rientrare e verificare una sola `a` (`61`), annotando eventuali riconnessioni.
