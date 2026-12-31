package net.zaick.duckterm;

import android.app.NativeActivity;
import android.app.PendingIntent;
import android.content.ContentResolver;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;

public final class DuckTermActivity extends NativeActivity {
    private static final int DOCUMENT = 201;
    // Solo sul thread UI. Il chiamante JNI aspetta invece sul worker del bundle.
    private CompletableFuture<String> pending;

    // L'anteprima fra le app recenti resta sul telefono, con ciò che c'era in console. Gli screenshot
    // fatti apposta continuano a funzionare.
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) setRecentsScreenshotEnabled(false);
    }

    public String pickDocument(boolean create) throws InterruptedException, ExecutionException {
        CompletableFuture<String> result = new CompletableFuture<>();
        runOnUiThread(() -> {
            if (pending != null || isFinishing() || isDestroyed()) {
                result.completeExceptionally(new IllegalStateException());
                return;
            }
            pending = result;
            try {
                Intent intent = new Intent(create ? Intent.ACTION_CREATE_DOCUMENT : Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType(create ? "application/octet-stream" : "*/*");
                if (create) intent.putExtra(Intent.EXTRA_TITLE, "DuckTerm.duckterm");
                startActivityForResult(intent, DOCUMENT);
            } catch (RuntimeException error) {
                pending = null;
                result.completeExceptionally(error);
            }
        });
        return result.get();
    }

    @Override protected void onActivityResult(int request, int code, Intent data) {
        super.onActivityResult(request, code, data);
        if (request != DOCUMENT || pending == null) return;
        CompletableFuture<String> result = pending;
        pending = null;
        Uri uri = data == null ? null : data.getData();
        if (code == RESULT_CANCELED) {
            result.complete(null);
        } else if (code == RESULT_OK && uri != null && ContentResolver.SCHEME_CONTENT.equals(uri.getScheme())) {
            result.complete(uri.toString());
        } else {
            result.completeExceptionally(new IOException());
        }
    }

    @Override protected void onDestroy() {
        if (pending != null) {
            pending.complete(null);
            pending = null;
        }
        super.onDestroy();
    }

    // Le risposte del sistema all'installazione in corso: una sola per volta, la chiede il worker.
    private static final LinkedBlockingQueue<Intent> ANSWERS = new LinkedBlockingQueue<>();

    static void installed(Intent answer) {
        ANSWERS.add(answer);
    }

    /**
     * Installa sopra a questa la versione già controllata da Rust. Da Android 12 il sistema può non chiedere
     * nulla, perché l'app aggiorna sé stessa; altrimenti si apre la sua conferma. Riuscendo, il processo finisce
     * qui. Torna null se si è rinunciato, o perché non si può.
     */
    public String installUpdate(String path) throws IOException, InterruptedException {
        File apk = new File(path);
        PackageInstaller installer = getPackageManager().getPackageInstaller();
        for (PackageInstaller.SessionInfo old : installer.getMySessions()) {
            try {
                installer.abandonSession(old.getSessionId());
            } catch (RuntimeException gone) {
                // Finita nel frattempo.
            }
        }
        ANSWERS.clear();
        PackageInstaller.SessionParams params = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        params.setAppPackageName(getPackageName());
        params.setSize(apk.length());
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED);
        }
        int id = installer.createSession(params);
        try (PackageInstaller.Session session = installer.openSession(id)) {
            try (InputStream from = new FileInputStream(apk); OutputStream to = session.openWrite("DuckTerm", 0, apk.length())) {
                byte[] part = new byte[1 << 16];
                for (int n = from.read(part); n >= 0; n = from.read(part)) to.write(part, 0, n);
                session.fsync(to);
            }
            // Il sistema ci scrive dentro l'esito: deve poter cambiare, ma la destinazione è fissa.
            int flags = PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ? PendingIntent.FLAG_MUTABLE : 0);
            session.commit(PendingIntent.getBroadcast(this, id, new Intent(this, InstallReceiver.class), flags).getIntentSender());
        }
        while (true) {
            Intent answer = ANSWERS.poll(10, TimeUnit.MINUTES);
            if (answer == null) {
                installer.abandonSession(id);
                return null;
            }
            if (answer.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, id) != id) continue;
            int status = answer.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
            if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                Intent ask = answer.getParcelableExtra(Intent.EXTRA_INTENT);
                if (ask == null) return "";
                runOnUiThread(() -> startActivity(ask));
                continue;
            }
            if (status == PackageInstaller.STATUS_FAILURE_ABORTED) return null;
            String why = answer.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
            return why == null ? "" : why;
        }
    }

    // Il descrittore passa a Rust, che lo chiude prima della rilettura.
    public int openDocument(String uri, boolean write) throws IOException {
        try (ParcelFileDescriptor file = getContentResolver().openFileDescriptor(Uri.parse(uri), write ? "wt" : "r")) {
            if (file == null) throw new IOException();
            return file.detachFd();
        }
    }
}
