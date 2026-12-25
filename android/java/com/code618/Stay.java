package com.code618;

import android.app.Application;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;
import android.os.SystemClock;
import android.util.Log;

/**
 * Has the app stay in touch with the computer while the user looks at something
 * else: the foreground service that keeps its process and its network going, with
 * the screen off too, and the one silent notification that says so.
 *
 * <p>Rust tells it what to say ({@link #show}) and that it is over ({@link #end}),
 * on any thread. All else runs on the main thread.
 */
public final class Stay {
    private static final String CHANNEL = "in-touch";
    private static final int NOTIFICATION = 618;
    /** Android drops what changes more often than it likes, and each change costs battery. */
    private static final long SHOW_EVERY_MS = 5_000;
    /** {@code Notification.EXTRA_REQUEST_PROMOTED_ONGOING}, of Android 16's second release. */
    private static final String PROMOTED = "android.requestPromotedOngoing";

    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private static Application app;
    /** What Rust last told it to say; null: the app need not stay. */
    private static State state;
    /** There while it runs in the foreground. */
    private static Service service;
    /** It was asked for and did not start yet. */
    private static boolean starting;
    private static long shownAt;
    private static boolean due;
    /** The app's activity went away: what its engine still says is not shown. */
    private static boolean closed;
    private static PowerManager.WakeLock awake;
    private static WifiManager.WifiLock wifi;

    private Stay() {}

    private static final class State {
        final String title;
        final String text;

        State(String title, String text) {
            this.title = title;
            this.text = text;
        }

        boolean says(String title, String text) {
            return this.title.equals(title) && this.text.equals(text);
        }
    }

    /** Rust's: the app is to stay in touch, and to say this. */
    public static void show(Context context, String title, String text) {
        Application application = (Application) context.getApplicationContext();
        MAIN.post(() -> {
            if (closed) return;
            init(application);
            if (state != null && state.says(title, text)) return;
            state = new State(title, text);
            keepAwake();
            if (service == null) begin();
            else showSoon();
        });
    }

    /** Rust's: it need not any more. */
    public static void end() {
        MAIN.post(Stay::stop);
    }

    private static void init(Application application) {
        if (app != null) return;
        app = application;
        NotificationChannel channel = new NotificationChannel(CHANNEL, "In touch",
                NotificationManager.IMPORTANCE_LOW);
        channel.setDescription("What your threads are at, while the app is in touch with your computer");
        channel.setShowBadge(false);
        Shade.manager(app).createNotificationChannel(channel);
        Screen.follow(app, new Screen.Follower() {
            @Override public void opened() {
                closed = false;
            }
            @Override public void resumed() {
                // In front the system lets it begin what it refused before.
                if (state != null && service == null) begin();
            }
            @Override public void closed() {
                close();
            }
        });
    }

    private static void begin() {
        if (starting) return;
        try {
            // The service shows the notification as it starts ({@link #attach}).
            app.startForegroundService(new Intent(app, StayService.class));
            starting = true;
        } catch (RuntimeException e) {
            // Android 12 and later begin none from the background. The app goes on for as
            // long as it is let, and it is tried again once the app is in front.
            Log.w(Shade.TAG, "618code: the service is not started: " + e.getMessage());
        }
    }

    /** The service started: it is to be in the foreground at once, whatever it is for by now. */
    static void attach(Service s) {
        starting = false;
        init(s.getApplication());
        Notification notification = state != null
                ? notification()
                : Shade.builder(app, CHANNEL).setContentTitle("618code").build();
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                // The computer, over the network. Unlike one that moves data, which Android 15
                // ends after six hours, it may last.
                s.startForeground(NOTIFICATION, notification,
                        ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE);
            } else {
                s.startForeground(NOTIFICATION, notification);
            }
            service = s;
        } catch (RuntimeException e) {
            // Refused so late, where the user left the app meanwhile: tried again as they come back.
            Log.w(Shade.TAG, "618code: the service is not in the foreground: " + e.getMessage());
            s.stopSelf();
        }
        // Over before the service was there.
        if (state == null) stop();
    }

    /** The service is gone, by the system's or the user's will too. */
    static void detach(Service s) {
        if (service == s) service = null;
    }

    /**
     * The app was swiped away from the recent ones, or its page is gone for good:
     * its engine goes too, and nobody would tell this to end.
     */
    static void close() {
        closed = true;
        stop();
    }

    private static void stop() {
        state = null;
        letSleep();
        if (service != null) {
            service.stopForeground(Service.STOP_FOREGROUND_REMOVE);
            service.stopSelf();
            service = null;
        }
    }

    /** Shows what it is to say, now or in a moment. */
    private static void showSoon() {
        if (due) return;
        long wait = shownAt + SHOW_EVERY_MS - SystemClock.uptimeMillis();
        if (wait > 0) {
            due = true;
            MAIN.postDelayed(() -> {
                due = false;
                if (state != null && service != null) showSoon();
            }, wait);
            return;
        }
        Shade.manager(app).notify(NOTIFICATION, notification());
    }

    private static Notification notification() {
        shownAt = SystemClock.uptimeMillis();
        Notification.Builder builder = Shade.builder(app, CHANNEL)
                .setContentTitle(state.title)
                .setContentText(state.text)
                .setStyle(new Notification.BigTextStyle().bigText(state.text))
                .setCategory(Notification.CATEGORY_SERVICE)
                .setContentIntent(Shade.opens(app, null))
                .setOngoing(true)
                // Else Android folds it together with what is new in the threads.
                .setGroup(CHANNEL)
                .setShowWhen(false)
                .setOnlyAlertOnce(true);
        builder.getExtras().putBoolean(PROMOTED, true);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE);
        }
        return builder.build();
    }

    /**
     * With the screen off the processor sleeps, and with it the word this phone owes the
     * computer now and then, which would take it for gone.
     */
    @SuppressWarnings("deprecation") // The Wi-Fi mode, which older ones need.
    private static void keepAwake() {
        if (awake == null) {
            PowerManager power = (PowerManager) app.getSystemService(Context.POWER_SERVICE);
            awake = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "618code:in-touch");
            awake.setReferenceCounted(false);
            WifiManager manager = (WifiManager) app.getSystemService(Context.WIFI_SERVICE);
            // Since Android 14 it does something only with the screen on.
            wifi = manager.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "618code:in-touch");
            wifi.setReferenceCounted(false);
        }
        awake.acquire();
        wifi.acquire();
    }

    private static void letSleep() {
        if (awake == null) return;
        if (awake.isHeld()) awake.release();
        if (wifi.isHeld()) wifi.release();
    }
}
