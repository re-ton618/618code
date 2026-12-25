package com.code618;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.util.Size;
import android.view.Gravity;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.widget.TextView;

/**
 * What {@link ScanActivity} shows: over all of the page what the camera sees, darker but
 * for a square, a line under it, and the bar of the app's pages on top, its cells the way
 * back and the light. In the colors of the app's own theme, Dark Modern, whatever the app is
 * drawn in: the camera's page is dark in any.
 */
final class ScanPage extends ViewGroup {
    private static final int CARD = 0xff181818;
    private static final int BORDER = 0xff2b2b2b;
    private static final int TEXT = 0xffcccccc;
    private static final int BRIGHT = 0xffffffff;
    private static final int ACCENT = 0xff0078d4;
    /** A tenth of the accent on {@link #CARD}. */
    private static final int CHOSEN = 0xff162231;
    private static final int DARKER = 0x99000000;
    /** The bar's height, its line included, and its cells' sides (`shell::phone::BAR_HEIGHT`). */
    private static final int BAR = 52;
    /** The square's side at most, and the least that is left around it. */
    private static final int FRAME = 280;
    private static final int AROUND = 32;
    /** Between the frame and the line under it. */
    private static final int GAP = 20;
    private static final int TEXT_SIZE = 14;

    final SurfaceView seen;
    final Cell back;
    final Cell light;
    private final TextView title;
    private final TextView help;
    private final Over over;
    /** What the camera sees, in pixels, as it is drawn now; null: nothing yet. */
    private Size picture;
    /** The system's bars and the camera's hole. */
    private final Rect taken = new Rect();
    private final Rect frame = new Rect();

    ScanPage(Context context) {
        super(context);
        setBackgroundColor(Color.BLACK);
        seen = new SurfaceView(context);
        over = new Over(context);
        title = text("Scan the code", TEXT);
        title.setGravity(Gravity.CENTER_VERTICAL);
        title.setAccessibilityHeading(true);
        help = text("Press the phone in the top bar of 618code on your computer, "
                + "and hold the camera at the code it shows.", BRIGHT);
        help.setGravity(Gravity.CENTER_HORIZONTAL);
        back = new Cell(context, "Back", Cell.ARROW);
        light = new Cell(context, "Light", Cell.TORCH);
        light.setVisibility(GONE);
        addView(seen);
        addView(over);
        addView(title);
        addView(help);
        addView(back);
        addView(light);
    }

    /** What the camera sees is this large from now on, as it is drawn. */
    void shows(Size picture) {
        this.picture = picture;
        requestLayout();
    }

    private TextView text(String says, int color) {
        TextView view = new TextView(getContext());
        view.setText(says);
        view.setTextColor(color);
        view.setTextSize(TEXT_SIZE);
        return view;
    }

    private int points(int of) {
        return Math.round(of * getResources().getDisplayMetrics().density);
    }

    @Override
    @SuppressWarnings("deprecation") // What replaced it is of Android 11.
    public WindowInsets onApplyWindowInsets(WindowInsets insets) {
        taken.set(insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
                insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom());
        requestLayout();
        return insets.consumeSystemWindowInsets();
    }

    @Override
    protected void onMeasure(int width, int height) {
        setMeasuredDimension(MeasureSpec.getSize(width), MeasureSpec.getSize(height));
    }

    @Override
    protected void onLayout(boolean changed, int l, int t, int r, int b) {
        int width = r - l;
        int height = b - t;
        int bar = points(BAR);
        int line = points(1);
        int top = taken.top + bar;
        // All of the page is filled, and what of the picture is over is out of it.
        Size drawn = picture != null ? picture : new Size(width, height);
        float larger = Math.max((float) width / drawn.getWidth(), (float) height / drawn.getHeight());
        place(seen, (width - Math.round(drawn.getWidth() * larger)) / 2,
                (height - Math.round(drawn.getHeight() * larger)) / 2,
                Math.round(drawn.getWidth() * larger), Math.round(drawn.getHeight() * larger));

        place(back, taken.left, taken.top, bar, bar - line);
        place(light, width - taken.right - bar, taken.top, bar, bar - line);
        int beside = taken.left + bar + points(12);
        place(title, beside, taken.top, width - taken.right - bar - beside, bar - line);

        // The square and its line are in the middle of what is left, one over the other.
        int left = taken.left + points(AROUND);
        int wide = width - taken.right - points(AROUND) - left;
        int most = Math.min(wide, points(FRAME) * 5 / 4);
        help.measure(MeasureSpec.makeMeasureSpec(most, MeasureSpec.EXACTLY), MeasureSpec.UNSPECIFIED);
        int under = points(GAP) + help.getMeasuredHeight();
        int tall = height - taken.bottom - top - points(GAP) * 2;
        int side = Math.max(0, Math.min(points(FRAME), Math.min(wide, tall - under)));
        int from = top + points(GAP) + (tall - under - side) / 2;
        int middle = left + wide / 2;
        frame.set(middle - side / 2, from, middle - side / 2 + side, from + side);
        place(help, middle - most / 2, frame.bottom + points(GAP), most, help.getMeasuredHeight());
        place(over, 0, 0, width, height);
        over.invalidate();
    }

    private static void place(View view, int left, int top, int width, int height) {
        view.measure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY),
                MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY));
        view.layout(left, top, left + width, top + height);
    }

    /** Over what the camera sees, under the words and the cells: what is dark, the frame, the bar. */
    private final class Over extends View {
        private final Paint paint = new Paint();

        Over(Context context) {
            super(context);
        }

        @Override
        protected void onDraw(Canvas canvas) {
            int width = getWidth();
            int line = points(1);
            int bar = taken.top + points(BAR);
            fill(canvas, DARKER, 0, bar, width, frame.top);
            fill(canvas, DARKER, 0, frame.bottom, width, getHeight());
            fill(canvas, DARKER, 0, frame.top, frame.left, frame.bottom);
            fill(canvas, DARKER, frame.right, frame.top, width, frame.bottom);
            fill(canvas, BRIGHT, frame.left, frame.top, frame.right, frame.top + line);
            fill(canvas, BRIGHT, frame.left, frame.bottom - line, frame.right, frame.bottom);
            fill(canvas, BRIGHT, frame.left, frame.top, frame.left + line, frame.bottom);
            fill(canvas, BRIGHT, frame.right - line, frame.top, frame.right, frame.bottom);
            fill(canvas, CARD, 0, 0, width, bar - line);
            fill(canvas, BORDER, 0, bar - line, width, bar);
        }

        private void fill(Canvas canvas, int color, int left, int top, int right, int bottom) {
            paint.setColor(color);
            canvas.drawRect(left, top, right, bottom, paint);
        }
    }

    /** A cell of the bar: an icon, and a line at the side of the title. */
    static final class Cell extends View {
        /** Lucide's "arrow-left" and "flashlight", as they are drawn on 24 by 24. */
        static final Path ARROW = new Path();
        static final Path TORCH = new Path();

        static {
            ARROW.moveTo(12, 19);
            ARROW.lineTo(5, 12);
            ARROW.lineTo(12, 5);
            ARROW.moveTo(19, 12);
            ARROW.lineTo(5, 12);

            TORCH.moveTo(18, 6);
            TORCH.cubicTo(18, 8, 16, 8, 16, 10);
            TORCH.lineTo(16, 20);
            TORCH.cubicTo(16, 21.1f, 15.1f, 22, 14, 22);
            TORCH.lineTo(10, 22);
            TORCH.cubicTo(8.9f, 22, 8, 21.1f, 8, 20);
            TORCH.lineTo(8, 10);
            TORCH.cubicTo(8, 8, 6, 8, 6, 6);
            TORCH.lineTo(6, 2);
            TORCH.lineTo(18, 2);
            TORCH.close();
            TORCH.moveTo(6, 6);
            TORCH.lineTo(18, 6);
            TORCH.moveTo(12, 12);
            TORCH.lineTo(12, 13);
        }

        private static final int ICON = 20;

        private final Path icon;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);

        Cell(Context context, String name, Path icon) {
            super(context);
            this.icon = icon;
            setContentDescription(name);
            setClickable(true);
            setFocusable(true);
        }

        @Override
        protected void drawableStateChanged() {
            super.drawableStateChanged();
            invalidate();
        }

        @Override
        protected void onDraw(Canvas canvas) {
            float density = getResources().getDisplayMetrics().density;
            float line = Math.round(density);
            boolean on = isSelected();
            if (on || isPressed()) canvas.drawColor(on ? CHOSEN : BORDER);
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(BORDER);
            // Each owns the line between it and the title.
            float at = icon == ARROW ? getWidth() - line : 0;
            canvas.drawRect(at, 0, at + line, getHeight(), paint);
            float scale = ICON * density / 24;
            canvas.translate((getWidth() - ICON * density) / 2, (getHeight() - ICON * density) / 2);
            canvas.scale(scale, scale);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(2);
            paint.setStrokeCap(Paint.Cap.ROUND);
            paint.setStrokeJoin(Paint.Join.ROUND);
            paint.setColor(on ? ACCENT : TEXT);
            canvas.drawPath(icon, paint);
        }
    }
}
