package com.code618;

import android.app.Service;
import android.content.Intent;
import android.os.IBinder;

/** Keeps the app going while the user looks at something else ({@link Stay}). */
public final class StayService extends Service {
    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        Stay.attach(this);
        return START_NOT_STICKY;
    }

    /** Swiped away from the recent apps: the app's engine goes with its page. */
    @Override
    public void onTaskRemoved(Intent root) {
        Stay.close();
        super.onTaskRemoved(root);
    }

    @Override
    public void onDestroy() {
        Stay.detach(this);
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
