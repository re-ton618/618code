package com.code618;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Rect;
import android.os.Build;
import android.os.Bundle;
import android.util.Size;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;

/**
 * A page over the app's that reads a QR code with the camera, and answers with what it
 * says: {@code RESULT_OK} and the text, {@link #NO_CAMERA} and why, or
 * {@code RESULT_CANCELED} where the user went back. It asks for the camera itself. Rust
 * starts it ({@code src/android/scanner.rs}).
 */
public final class ScanActivity extends Activity implements SurfaceHolder.Callback, Camera.Follower {
    static final int NO_CAMERA = RESULT_FIRST_USER;
    static final String TEXT = "text";

    private ScanPage page;
    /** The one that is looked through; null until it may be. */
    private Camera.Which which;
    /** It, while it is open. */
    private Camera camera;
    private boolean inFront;

    @Override
    @SuppressWarnings("deprecation") // What replaced it is of Android 11.
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Window window = getWindow();
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false);
        } else {
            window.getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                    | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                    | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN);
        }
        window.setStatusBarColor(0);
        window.setNavigationBarColor(0);
        page = new ScanPage(this);
        page.back.setOnClickListener(cell -> finish());
        page.light.setOnClickListener(cell -> {
            cell.setSelected(!cell.isSelected());
            if (camera != null) camera.light(cell.isSelected());
        });
        page.seen.getHolder().addCallback(this);
        setContentView(page);
        if (isAllowed()) choose();
        // Made again while it is asked: the answer comes to this one.
        else if (state == null) requestPermissions(new String[] {Manifest.permission.CAMERA}, 0);
    }

    private boolean isAllowed() {
        return checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED;
    }

    @Override
    public void onRequestPermissionsResult(int request, String[] asked, int[] answers) {
        if (isAllowed()) {
            choose();
            open();
        } else if (answers.length == 0) {
            // It was not answered, but put away.
            finish();
        } else {
            answer(NO_CAMERA, "618code may not use the camera. Allow it in Android's settings, "
                    + "under this app's permissions, or paste the code's text.");
        }
    }

    private void choose() {
        which = Camera.find(this);
        if (which == null) {
            answer(NO_CAMERA, "This phone has no camera that can be used. Paste the code's text instead.");
            return;
        }
        page.light.setVisibility(which.hasLight ? View.VISIBLE : View.GONE);
        page.seen.getHolder().setFixedSize(which.size.getWidth(), which.size.getHeight());
        fit();
    }

    /** Android draws the picture upright by itself. How it lies then is for the page to know. */
    @SuppressWarnings("deprecation") // What replaced it is of Android 11.
    private void fit() {
        if (which == null) return;
        int turned = getWindowManager().getDefaultDisplay().getRotation() * 90;
        boolean onItsSide = (which.turned - turned + 360) % 180 != 0;
        Size size = which.size;
        page.shows(onItsSide ? new Size(size.getHeight(), size.getWidth()) : size);
    }

    @Override
    public void onConfigurationChanged(Configuration now) {
        super.onConfigurationChanged(now);
        fit();
    }

    /** Opens the camera once the page is in front, it may be used, and there is where to draw. */
    private void open() {
        if (camera != null || which == null || !inFront) return;
        SurfaceHolder holder = page.seen.getHolder();
        Surface surface = holder.getSurface();
        Rect size = holder.getSurfaceFrame();
        if (!surface.isValid() || size.width() != which.size.getWidth()
                || size.height() != which.size.getHeight()) return;
        camera = new Camera(this, which, surface, this);
        camera.light(page.light.isSelected());
        camera.open();
    }

    private void close() {
        if (camera != null) camera.close();
        camera = null;
    }

    @Override
    protected void onResume() {
        super.onResume();
        inFront = true;
        open();
    }

    @Override
    protected void onPause() {
        inFront = false;
        close();
        super.onPause();
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {}

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        open();
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        close();
    }

    @Override
    public void read(String text) {
        close();
        answer(RESULT_OK, text);
    }

    @Override
    public void failed() {
        answer(NO_CAMERA, "The camera could not be opened: another app may be using it. "
                + "Try it again, or paste the code's text.");
    }

    private void answer(int code, String text) {
        setResult(code, new Intent().putExtra(TEXT, text));
        finish();
    }
}
