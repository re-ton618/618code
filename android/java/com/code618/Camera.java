package com.code618;

import android.annotation.SuppressLint;
import android.content.Context;
import android.graphics.ImageFormat;
import android.graphics.SurfaceTexture;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.media.Image;
import android.media.ImageReader;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;
import android.util.Log;
import android.util.Size;
import android.view.Surface;

import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.List;

/**
 * The phone's camera, from {@link #open} to {@link #close}, once: what it sees is drawn on
 * a surface and looked through for a code. All on the main thread but the looking through.
 */
final class Camera {
    /** Hears of it, on the main thread, and of nothing once it is closed. */
    interface Follower {
        void read(String text);

        void failed();
    }

    /** One that can be had, and how it sees. */
    static final class Which {
        final String id;
        /** The size of its pictures: of what is drawn, and of what is looked through. */
        final Size size;
        /** How far its pictures are turned from the phone as it is meant to be held, in degrees. */
        final int turned;
        final boolean hasLight;
        final boolean keepsSharp;

        private Which(String id, Size size, CameraCharacteristics of) {
            this.id = id;
            this.size = size;
            turned = or(of.get(CameraCharacteristics.SENSOR_ORIENTATION), 90);
            hasLight = or(of.get(CameraCharacteristics.FLASH_INFO_AVAILABLE), false);
            int[] modes = or(of.get(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES), new int[0]);
            keepsSharp = Arrays.stream(modes)
                    .anyMatch(mode -> mode == CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE);
        }
    }

    /** As many points as read a code from an arm's length, and are looked through in a blink. */
    private static final int POINTS = 1280 * 960;
    /** What every camera can draw and give at once (its preview sizes). */
    private static final Size MOST = new Size(1920, 1080);

    private final CameraManager manager;
    private final Which which;
    private final Surface surface;
    private final Follower follower;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final HandlerThread looking = new HandlerThread("618code codes");
    private final Codes codes = new Codes();
    /** Held while a picture is taken out of it, which must not be closed then. */
    private final ImageReader pictures;
    private byte[] light = new byte[0];
    private CameraDevice device;
    private CameraCaptureSession session;
    private boolean isLit;
    /** Read by the thread that looks, too. */
    private volatile boolean closed;

    Camera(Context context, Which which, Surface surface, Follower follower) {
        manager = manager(context);
        this.which = which;
        this.surface = surface;
        this.follower = follower;
        pictures = ImageReader.newInstance(which.size.getWidth(), which.size.getHeight(),
                ImageFormat.YUV_420_888, 2);
        looking.start();
        pictures.setOnImageAvailableListener(this::look, new Handler(looking.getLooper()));
    }

    private static CameraManager manager(Context context) {
        return (CameraManager) context.getSystemService(Context.CAMERA_SERVICE);
    }

    private static <T> T or(T value, T other) {
        return value != null ? value : other;
    }

    /** The one to read codes with: the first on the back, else any. Null: there is none. */
    static Which find(Context context) {
        Which any = null;
        try {
            CameraManager manager = manager(context);
            for (String id : manager.getCameraIdList()) {
                CameraCharacteristics of = manager.getCameraCharacteristics(id);
                Size size = size(of.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP));
                if (size == null) continue;
                Which which = new Which(id, size, of);
                Integer facing = of.get(CameraCharacteristics.LENS_FACING);
                if (facing != null && facing == CameraCharacteristics.LENS_FACING_BACK) return which;
                if (any == null) any = which;
            }
        } catch (CameraAccessException | RuntimeException e) {
            Log.w(Shade.TAG, "618code: the cameras are not known", e);
        }
        return any;
    }

    /** Of the sizes it both draws and gives, the one closest to {@link #POINTS}. */
    private static Size size(StreamConfigurationMap sizes) {
        if (sizes == null || !sizes.isOutputSupportedFor(ImageFormat.YUV_420_888)) return null;
        // As a texture and a view's surface have it, which are one to the camera.
        List<Size> drawn = Arrays.asList(or(sizes.getOutputSizes(SurfaceTexture.class), new Size[0]));
        Size best = null;
        for (Size size : or(sizes.getOutputSizes(ImageFormat.YUV_420_888), new Size[0])) {
            if (!drawn.contains(size) || size.getWidth() > MOST.getWidth()
                    || size.getHeight() > MOST.getHeight()) continue;
            if (best == null || farOff(size) < farOff(best)) best = size;
        }
        return best;
    }

    private static int farOff(Size size) {
        return Math.abs(size.getWidth() * size.getHeight() - POINTS);
    }

    @SuppressLint("MissingPermission") // Asked for before.
    void open() {
        try {
            manager.openCamera(which.id, new CameraDevice.StateCallback() {
                @Override public void onOpened(CameraDevice opened) {
                    if (closed) {
                        opened.close();
                        return;
                    }
                    device = opened;
                    begin();
                }

                @Override public void onDisconnected(CameraDevice lost) {
                    lost.close();
                    fail("another app took the camera", null);
                }

                @Override public void onError(CameraDevice lost, int error) {
                    lost.close();
                    fail("the camera's error " + error, null);
                }
            }, main);
        } catch (CameraAccessException | RuntimeException e) {
            fail("the camera does not open", e);
        }
    }

    @SuppressWarnings("deprecation") // What replaced it is of Android 9.
    private void begin() {
        try {
            device.createCaptureSession(Arrays.asList(surface, pictures.getSurface()),
                    new CameraCaptureSession.StateCallback() {
                        @Override public void onConfigured(CameraCaptureSession configured) {
                            if (closed) return;
                            session = configured;
                            see();
                        }

                        @Override public void onConfigureFailed(CameraCaptureSession failed) {
                            fail("the camera does not take " + which.size, null);
                        }
                    }, main);
        } catch (CameraAccessException | RuntimeException e) {
            fail("the camera does not begin", e);
        }
    }

    /** Has it see, with its light on or off. */
    private void see() {
        try {
            CaptureRequest.Builder request = device.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
            request.addTarget(surface);
            request.addTarget(pictures.getSurface());
            if (which.keepsSharp) {
                request.set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE);
            }
            if (which.hasLight) {
                request.set(CaptureRequest.FLASH_MODE,
                        isLit ? CaptureRequest.FLASH_MODE_TORCH : CaptureRequest.FLASH_MODE_OFF);
            }
            session.setRepeatingRequest(request.build(), null, null);
        } catch (CameraAccessException | RuntimeException e) {
            fail("the camera does not see", e);
        }
    }

    void light(boolean on) {
        isLit = on;
        if (session != null) see();
    }

    /** Looks for a code in the newest picture. On a thread of its own. */
    private void look(ImageReader from) {
        int stride;
        synchronized (pictures) {
            if (closed) return;
            try (Image image = from.acquireLatestImage()) {
                if (image == null) return;
                Image.Plane plane = image.getPlanes()[0];
                ByteBuffer points = plane.getBuffer();
                stride = plane.getRowStride();
                if (light.length < points.remaining()) light = new byte[points.remaining()];
                points.get(light, 0, points.remaining());
            }
        }
        String text = codes.read(light, stride, which.size.getWidth(), which.size.getHeight());
        if (text == null) return;
        main.post(() -> {
            if (!closed) follower.read(text);
        });
    }

    private void fail(String why, Exception e) {
        if (closed) return;
        Log.w(Shade.TAG, "618code: " + why, e);
        close();
        follower.failed();
    }

    void close() {
        if (closed) return;
        closed = true;
        if (device != null) device.close();
        looking.quit();
        synchronized (pictures) {
            pictures.close();
        }
    }
}
