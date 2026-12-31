package net.zaick.duckterm;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Riceve dal sistema com'è andata un'installazione. Non è esposto: un'altra app non può rispondere al suo posto. */
public final class InstallReceiver extends BroadcastReceiver {
    @Override public void onReceive(Context context, Intent intent) {
        DuckTermActivity.installed(intent);
    }
}
