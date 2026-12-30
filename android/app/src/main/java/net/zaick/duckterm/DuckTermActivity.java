package net.zaick.duckterm;

import android.app.NativeActivity;
import android.content.ContentResolver;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;

import java.io.IOException;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;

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

    // Il descrittore passa a Rust, che lo chiude prima della rilettura.
    public int openDocument(String uri, boolean write) throws IOException {
        try (ParcelFileDescriptor file = getContentResolver().openFileDescriptor(Uri.parse(uri), write ? "wt" : "r")) {
            if (file == null) throw new IOException();
            return file.detachFd();
        }
    }
}
