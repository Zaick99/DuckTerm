# Firma delle release

Questa procedura sostituisce le istruzioni precedenti sulla firma facoltativa o successiva alla pubblicazione. Non ci sono chiavi di produzione predefinite. Proteggere `main`, il workflow, i secret e le modifiche a `assets/signers.pub` con revisione indipendente.

## Android

Recuperare il **keystore originale** da una copia protetta, con alias e password (uguale per archivio e chiave). Verificare su un APK già distribuito e di provenienza certa `apksigner verify --print-certs vecchio.apk`. Registrare il valore `Signer #1 certificate SHA-256 digest` (64 cifre esadecimali senza separatori), non lo SHA-256 del file APK. Confrontarlo con `keytool -exportcert -keystore /percorso/release.jks -alias ALIAS | sha256sum` in una shell con `pipefail`. Non ricavare il valore atteso dal nuovo APK in CI.

- Actions: impostare i secret `ANDROID_KEYSTORE_BASE64` (contenuto binario codificato Base64), `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` e la **variabile** `ANDROID_CERT_SHA256` verificata separatamente. La decodifica avviene in un file temporaneo privato, eliminato all'uscita.
- In locale: esportare `ANDROID_KEYSTORE` (percorso assoluto), `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_CERT_SHA256`. Eseguire `android/build.sh` con SDK, NDK, cargo-ndk, Gradle e apksigner. Solo dopo verifica della firma e del certificato viene copiato `dist/DuckTerm-<versione>-android.apk`.
- Solo per prove: `android/build.sh --preview` usa una chiave temporanea e produce `dist/DuckTerm-<versione>-android-preview.apk`, mai tra gli allegati di release. Usa lo stesso ID applicazione: provare su un emulatore o profilo separato.

Se le vecchie chiavi erano usa e getta e non sono recuperabili, non esiste un aggiornamento diretto con una chiave diversa. Prima della prima release stabile il responsabile deve approvvigionare e custodire fuori dal repository una chiave definitiva con backup cifrato, verificarne il certificato tramite un secondo canale e comunicarlo agli utenti. Esportare e verificare i dati prima di disinstallare la vecchia app e reinstallare: la disinstallazione può cancellare i dati locali. Non cambiare impronta per aggirare un errore.

## Desktop: firma offline prima di pubblicare

1. Il responsabile della firma deve disporre di una chiave OpenSSH Ed25519 dedicata, distinta da quelle Android, Git e Apple. Conservare la privata offline con backup protetto, **mai** su GitHub, neanche nei secret. Verificare l'impronta della pubblica con un secondo canale e aggiungere **solo** la pubblica a `assets/signers.pub` (una riga `ssh-ed25519 …` per chiave) prima della build. Un elenco vuoto impedisce sia la pubblicazione sia l'installazione automatica; non si scaricano chiavi dalla release.
2. Prima della firma completare le [prove fisiche Android e iOS](operations.md#mobile) per questo candidato e conservare il verbale con le impronte. Non promuovere in assenza di prove. Una nuova versione su `main` o un avvio manuale senza input prepara l'artefatto Actions `candidate-<SHA>` senza pubblicare. Annotare ID del run e commit. Scaricare l'artefatto di quel run concluso con successo in una directory vuota. Controllare provenienza, revisione, nomi, versione, certificato Android e integrità degli eseguibili prima di autorizzarli: non firmare alla cieca un elenco prodotto dalla CI. Da Bash con GNU coreutils, nella directory estratta:

   ```sh
   export LC_ALL=C
   sha256sum DuckTerm* | cmp - SHA256SUMS.txt
   ```

3. Trasferire il manifesto verificato senza cambiare byte o terminatori di riga sulla macchina di firma. Firmare e riportare **solo la firma** indietro:

   ```sh
   ssh-keygen -Y sign -n duckterm -f /percorso/chiave-offline SHA256SUMS.txt
   base64 < SHA256SUMS.txt.sig | tr -d '\n'
   ```

4. Per autorizzare la pubblicazione, avviare manualmente `Build and release` su `main` con `candidate` = ID numerico del run originale e `signature` = Base64 ottenuto sopra. Il workflow richiede lo stesso commit, verifica la firma SSH nel namespace `duckterm`, l'insieme dei file e tutte le impronte prima di creare la release con manifesto e firma. Se `main` è cambiato o l'artefatto è scaduto, creare e verificare un nuovo candidato; non riusare la firma.

### Transizione e rotazione

Le vecchie build che accettavano manifesti non firmati non diventano sicure retroattivamente. Distribuire la prima build con chiave incorporata tramite canale autenticato indipendente; verificare manualmente firma e hash prima dell'installazione. Anche una build compilata con elenco vuoto richiede questo passaggio manuale. Per una rotazione pianificata distribuire prima una versione ponte con entrambe le pubbliche, firmata con la vecchia privata. Passare alla nuova firma solo dopo la migrazione, poi rimuovere la pubblica precedente. Chi salta il ponte dovrà aggiornare manualmente. In caso di compromissione non affidarsi alla vecchia chiave per ristabilire la fiducia.

## Firme di piattaforma

La firma del manifesto non sostituisce Authenticode, Developer ID o il provisioning iOS. La variabile GitHub `REQUIRE_PLATFORM_SIGNATURES=1` blocca la preparazione di nuovi candidati se manca una firma Authenticode valida su uno degli eseguibili Windows, se macOS non supera Gatekeeper e la verifica del ticket di notarizzazione, o se il bundle iOS non ha profilo e firma Apple Distribution. Non firma i pacchetti e non verifica i candidati già preparati. Le build per sideload senza firma richiedono la modalità ordinaria. Non attivare il controllo globale prima di configurare le identità e i passaggi di firma: oggi Windows e iOS non firmano automaticamente.

## Provenienza del candidato

Il job `candidate` genera `DuckTerm-<versione>-provenance.json` prima di calcolare `SHA256SUMS.txt`. Il documento associa ogni pacchetto al proprio SHA-256, al commit, al repository, agli strumenti fissati dal workflow, all’hash di `Cargo.lock` e all’inventario dei pacchetti Rust risolti. La firma offline del manifesto copre anche il documento; il job di verifica lo ricalcola da sorgenti e pacchetti e rifiuta discrepanze. Verificare anche la corrispondenza tra le versioni dichiarate e i log della build. Un candidato precedente privo del documento va ricostruito.

Non è un’attestazione indipendente del runner né una SBOM del binario: include dipendenze opzionali e di altre piattaforme e non censisce librerie di sistema. Le immagini dei runner, gli SDK Apple e le patch del JDK possono cambiare. I controlli PR usano Rust stable e la versione minima; la release fissa Rust, cargo-ndk, NDK e Gradle. `--locked` blocca la risoluzione Cargo, non impedisce una modifica intenzionale del lockfile nel commit: esaminarne il diff.

## Verifiche locali

`cargo test --locked --lib update` e `python3 tests/signing.py` (Linux, PyYAML, Bash, GNU coreutils, OpenSSH, JDK, `aapt` e `apksigner` nel PATH). Le prove usano chiavi effimere; il test Android sostituisce la compilazione Rust/Gradle con un APK minimo, ma esegue firma e verifica reali. Il test di release esegue il blocco di verifica del workflow senza pubblicare.
