package com.code618;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.drawable.Icon;

/** What the app's notifications have in common. */
final class Shade {
    /** NSH's: one tag for all the app logs. */
    static final String TAG = "nsh";
    /** Where NSH looks for the name of the notification that was pressed (its {@code Notifications.java}). */
    private static final String PRESSED = "com.longbridge.nsh.NOTIFICATION";

    private static Icon icon;

    private Shade() {}

    static NotificationManager manager(Context context) {
        return (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
    }

    static Notification.Builder builder(Context context, String channel) {
        return new Notification.Builder(context, channel).setSmallIcon(icon(context));
    }

    /** Opens the app as its launcher does, telling it that {@code name} was pressed, if any was. */
    static PendingIntent opens(Context context, String name) {
        Intent launch = context.getPackageManager().getLaunchIntentForPackage(context.getPackageName());
        if (launch == null) return null;
        // As the launcher has it: with a package, it would begin the app beside the one there is.
        launch.setPackage(null);
        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED);
        if (name != null) launch.putExtra(PRESSED, name);
        // Those that differ in what they carry alone are one to Android, but for their numbers.
        int number = name == null ? 0 : name.hashCode();
        return PendingIntent.getActivity(context, number, launch,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    /** The launcher's one-colored icon, without the margin that it is masked in. */
    private static Icon icon(Context context) {
        if (icon != null) return icon;
        int id = context.getResources()
                .getIdentifier("ic_launcher_monochrome", "mipmap", context.getPackageName());
        Bitmap whole = id == 0 ? null : BitmapFactory.decodeResource(context.getResources(), id);
        if (whole == null) return Icon.createWithResource(context, android.R.drawable.stat_notify_chat);
        // The safe zone: 66 of 108.
        int side = whole.getWidth() * 66 / 108;
        int from = (whole.getWidth() - side) / 2;
        Bitmap inner = Bitmap.createBitmap(whole, from, from, side, side);
        icon = Icon.createWithBitmap(Bitmap.createScaledBitmap(inner, 96, 96, true));
        return icon;
    }
}
