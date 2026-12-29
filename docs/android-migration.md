# Migrare DuckTerm su Android senza perdere la cassaforte

**Mantieni installazione e dati originali finché non hai importato e controllato una copia esterna in un altro profilo Android o su un altro dispositivo.** Una copia nella cartella privata di DuckTerm, il backup automatico del telefono o il solo messaggio di esportazione non bastano.

## Se Android rifiuta l’aggiornamento

Non cancellare i dati, non disinstallare e non forzare la sostituzione. Se la firma è diversa, chiedi a chi ha distribuito la versione installata un aggiornamento compatibile firmato con la stessa chiave. Se la vecchia versione esporta solo in una cartella privata, occorre prima trasferire il bundle cifrato fuori dall’app. Se non riesci a farlo o non conosci la password originale, fermati: installare un altro APK non recupera la cassaforte.

## 1. Crea una copia esterna

1. Sblocca la cassaforte originale. In **Impostazioni → Cassaforte → Esporta…** inserisci la password attuale e premi **Esporta**. Conserva quella password separatamente: anche se poi la cambi, il file richiede quella usata per esportarlo.
2. Nel selettore di Android crea un nuovo `DuckTerm.duckterm` in **Documenti** o su un supporto esterno di fiducia. Non sostituire l’ultima copia valida. Il file contiene segreti cifrati: non condividerlo pubblicamente.
3. Attendi la conferma: DuckTerm chiude il documento, lo riapre e confronta ogni byte con il bundle cifrato. Questo non prova che il cloud sia sincronizzato né che un altro profilo possa importarlo. Se annulli, l’app si interrompe o la verifica fallisce, non usare l’eventuale file incompleto. Riprova con un altro nome o provider. Il limite è 64 MiB.

## 2. Prova il ripristino senza toccare l’originale

1. Copia il documento cifrato in una posizione accessibile da un **altro profilo o dispositivo**. Usa lì un’installazione di fiducia con cassaforte vuota. Non usare l’originale come prova.
2. Apri **Impostazioni → Cassaforte → Importa… → Scegli…**, seleziona la copia e inserisci la password usata al momento dell’esportazione. Il segno di spunta indica solo che il file è stato letto. Premi **Importa**. Se manca una cassaforte, ne viene creata una con quella password. Se esiste già, sbloccala prima e lascia disattivata la sostituzione dei nomi uguali salvo scelta esplicita. Le preferenze sono facoltative.
3. Controlla il riepilogo, chiudi e riapri DuckTerm, sblocca la cassaforte e confronta connessioni, gruppi e chiavi. Prova una connessione nota. Il bundle è una configurazione, non una copia di tutti i file del terminale: conserva separatamente i file necessari, incluse eventuali chiavi esterne non leggibili all’esportazione.
4. Se la password viene rifiutata, il file risulta alterato o manca qualcosa, **fermati e conserva l’originale**. Ripeti l’esportazione e il test. Solo dopo un ripristino verificato valuta la migrazione definitiva. Conserva la copia esterna verificata e ripeti l’importazione sulla destinazione finale.
