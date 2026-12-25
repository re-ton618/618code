package com.code618;

import com.google.zxing.BinaryBitmap;
import com.google.zxing.DecodeHintType;
import com.google.zxing.LuminanceSource;
import com.google.zxing.PlanarYUVLuminanceSource;
import com.google.zxing.ReaderException;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;

import java.util.Collections;
import java.util.Map;

/** Reads the QR code in a picture of the camera's. Plain Java, so that it is tried without a phone. */
final class Codes {
    private static final Map<DecodeHintType, ?> HINTS =
            Collections.singletonMap(DecodeHintType.TRY_HARDER, Boolean.TRUE);

    private final QRCodeReader reader = new QRCodeReader();

    /**
     * What the code says, or null where none can be read. {@code light} is how light each
     * point is, {@code stride} of them a line. Looked at is the square in the middle, as
     * wide as the picture is high: whatever way the phone is held, the frame is in it.
     */
    String read(byte[] light, int stride, int width, int height) {
        int side = Math.min(width, height);
        LuminanceSource picture = new PlanarYUVLuminanceSource(light, stride, height,
                (width - side) / 2, (height - side) / 2, side, side, false);
        String said = read(picture);
        // A light code on a dark page.
        return said != null ? said : read(picture.invert());
    }

    private String read(LuminanceSource picture) {
        try {
            return reader.decode(new BinaryBitmap(new HybridBinarizer(picture)), HINTS).getText();
        } catch (ReaderException e) {
            return null;
        } finally {
            reader.reset();
        }
    }
}
