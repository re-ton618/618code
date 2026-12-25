package com.code618;

import android.app.Activity;
import android.app.Application;
import android.os.Bundle;

/**
 * The app's activity, for the service beside it. Its engine, and the line to the
 * computer with it, goes as the activity does, and a new one comes with the next.
 * Of two, as when the app is opened again while the one before still closes, only
 * the newest counts. Everything here runs on the main thread.
 */
final class Screen implements Application.ActivityLifecycleCallbacks {
    private static final String ACTIVITY = "com.longbridge.nsh.AppActivity";

    /** Hears of the activity that counts. */
    interface Follower {
        /** There is one, whose engine is still to come. */
        void opened();

        /** The user looks at it. */
        void resumed();

        /** It is gone for good, and its engine: whatever that still says comes too late. */
        void closed();
    }

    private final Follower follower;
    /** The one that counts; null: none, or none was seen yet. */
    private Activity current;

    private Screen(Follower follower) {
        this.follower = follower;
    }

    /** Has {@code follower} hear of the activity from now on. */
    static void follow(Application app, Follower follower) {
        app.registerActivityLifecycleCallbacks(new Screen(follower));
    }

    private static boolean isApps(Activity a) {
        return ACTIVITY.equals(a.getClass().getName());
    }

    @Override public void onActivityCreated(Activity a, Bundle state) {
        if (!isApps(a)) return;
        if (current != null) follower.closed();
        current = a;
        follower.opened();
    }

    @Override public void onActivityResumed(Activity a) {
        if (!isApps(a)) return;
        if (current == null) current = a;
        if (current == a) follower.resumed();
    }

    @Override public void onActivityPaused(Activity a) {
        if (isApps(a) && current == null) current = a;
    }

    @Override public void onActivityDestroyed(Activity a) {
        if (!isApps(a) || current != null && current != a) return;
        current = null;
        // Made again at once, for another size of the screen, say: its engine stays.
        if (!a.isChangingConfigurations()) follower.closed();
    }

    @Override public void onActivityStarted(Activity a) {}
    @Override public void onActivityStopped(Activity a) {}
    @Override public void onActivitySaveInstanceState(Activity a, Bundle state) {}
}
