package com.code618;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.content.Context;
import android.media.AudioAttributes;
import android.net.Uri;

/**
 * What is new in a thread: a notification for each, which takes the place of the
 * last one of that thread, and a channel for each kind, so that the user can have
 * one of them sound otherwise or not at all. Called by Rust, on any thread.
 */
public final class Notices {
    /** Those of the threads differ by their tags. The one of {@link Stay} is another. */
    private static final int NOTIFICATION = 1;

    private Notices() {}

    /** Shows it under {@code name}, which a press on it tells the app. */
    public static void show(Context context, String channel, String name, String title, String says) {
        NotificationManager manager = Shade.manager(context);
        makeChannels(context, manager);
        manager.notify(name, NOTIFICATION, Shade.builder(context, channel)
                .setContentTitle(title)
                .setContentText(says)
                .setStyle(new Notification.BigTextStyle().bigText(says))
                .setShowWhen(true)
                // Else Android folds several into one, and a press on that opens no thread.
                .setGroup(name)
                .setAutoCancel(true)
                .setContentIntent(Shade.opens(context, name))
                .build());
    }

    public static void takeBack(Context context, String name) {
        Shade.manager(context).cancel(name, NOTIFICATION);
    }

    /** Making one again changes nothing the user set. */
    private static void makeChannels(Context context, NotificationManager manager) {
        // These two sound as the phone does, and pop up.
        NotificationChannel needsYou = new NotificationChannel("needs-you", "Needs you",
                NotificationManager.IMPORTANCE_HIGH);
        needsYou.setDescription("A thread asks for permission or has a question");
        needsYou.enableVibration(true);
        manager.createNotificationChannel(needsYou);
        NotificationChannel failed = new NotificationChannel("failed", "Failed",
                NotificationManager.IMPORTANCE_HIGH);
        failed.setDescription("A thread failed or reached its limit");
        failed.enableVibration(true);
        manager.createNotificationChannel(failed);
        // One low note, as on the computer.
        NotificationChannel finished = new NotificationChannel("finished", "Finished",
                NotificationManager.IMPORTANCE_DEFAULT);
        finished.setDescription("A thread is done");
        finished.setSound(Uri.parse("android.resource://" + context.getPackageName() + "/raw/finished"),
                new AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_NOTIFICATION)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build());
        manager.createNotificationChannel(finished);
    }
}
