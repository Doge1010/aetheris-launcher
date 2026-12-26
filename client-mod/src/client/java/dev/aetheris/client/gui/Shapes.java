package dev.aetheris.client.gui;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;

/**
 * Anti-aliased vector shapes (rounded rectangles, rings, dots and lines) shared by the HUD,
 * the menu chrome and the widget icons.
 *
 * <p>Minecraft's {@code fill} always draws whole GUI pixels, which at GUI scale 3 become 3x3
 * blocks and make rounded corners look stair-stepped. These helpers temporarily scale the pose
 * by {@code 1 / guiScale} so one unit is one physical framebuffer pixel and rasterise every
 * shape at native screen resolution. Each {@code fill} queues a render-state element, so the
 * rasterisers are built around issuing as few quads as possible: straight edges are drawn as
 * single tall strips (fractional edge columns are alpha-scaled), rounded corner rows are one
 * whole-pixel span per device row and consecutive rows that share a span are merged into one
 * quad, rounded-rect rings collapse their straight sides into two strips with per-row work
 * only in the corners, and line segments are drawn as a rotated capsule (one quad plus the
 * rounded ends). The shape is drawn in the current pose's coordinate space, so callers can
 * still translate / zoom / scale around it.</p>
 */
public final class Shapes {
    private Shapes() {}

    /**
     * Starts a new GUI render layer so everything queued afterwards is composited on top of
     * everything queued so far, regardless of geometric overlap.
     *
     * <p>Minecraft 26.x sorts GUI elements into nested render-state layers using each
     * element's bounds rounded out to whole GUI pixels. The shapes below are issued as many
     * small quads at device-pixel precision, so those rounded bounds do not nest cleanly and a
     * later element can be placed in a deeper layer than an earlier one it covers - which
     * repaints (erases) a row of the earlier shape (for example the header band cutting lines
     * through the logo tile and the selected tab pill). Opening a new stratum before each
     * drawing step keeps submission order exact; vanilla uses the same call before deferred
     * tooltips and the text preedit overlay.</p>
     */
    public static void nextLayer(GuiGraphicsExtractor ex) {
        ex.nextStratum();
    }

    /** Framebuffer pixels per GUI pixel (Minecraft's GUI scale, at least 1). */
    public static float pixelScale() {
        Minecraft mc = Minecraft.getInstance();
        if (mc == null || mc.getWindow() == null) {
            return 1.0f;
        }
        return Math.max(1, mc.getWindow().getGuiScale());
    }

    /**
     * Draws an anti-aliased rounded rectangle.
     *
     * @param x         left edge in current-pose GUI units
     * @param y         top edge in current-pose GUI units
     * @param w         width in current-pose GUI units
     * @param h         height in current-pose GUI units
     * @param radius    corner radius in current-pose GUI units (clamped to half the size)
     * @param fill      ARGB fill (alpha 0 = no fill)
     * @param border    ARGB border (alpha 0 or thickness 0 = no border)
     * @param thickness border thickness in current-pose GUI units
     */
    public static void roundedBox(
            GuiGraphicsExtractor ex,
            float x,
            float y,
            float w,
            float h,
            float radius,
            int fill,
            int border,
            float thickness
    ) {
        if (w <= 0.0f || h <= 0.0f) {
            return;
        }
        float minSide = Math.min(w, h);
        float r = Math.max(0.0f, Math.min(radius, minSide / 2.0f));
        float t = Math.max(0.0f, Math.min(thickness, minSide / 2.0f));
        boolean hasFill = (fill >>> 24) != 0;
        boolean hasBorder = t > 0.01f && (border >>> 24) != 0;
        if (!hasFill && !hasBorder) {
            return;
        }
        nextLayer(ex);
        float ps = pixelScale();
        ex.pose().pushMatrix();
        ex.pose().scale(1.0f / ps, 1.0f / ps);
        float dx = x * ps;
        float dy = y * ps;
        float dw = w * ps;
        float dh = h * ps;
        float dr = Math.min(r * ps, Math.min(dw, dh) / 2.0f);
        float dt = Math.min(t * ps, Math.min(dw, dh) / 2.0f);
        boolean hasInner = dw - dt * 2.0f > 0.01f && dh - dt * 2.0f > 0.01f;
        if (hasBorder) {
            if (!hasInner) {
                // Border covers the whole shape: a solid rounded box in the border colour.
                fillShape(ex, dx, dy, dw, dh, dr, border);
            } else if (hasFill) {
                // Draw only the border ring, then the interior fill, so the border never bleeds
                // behind translucent fills or leaves a seam inside opaque ones. Each part gets
                // its own layer so the fill is never reordered below the ring.
                strokeShape(ex, dx, dy, dw, dh, dr, dt, border);
                nextLayer(ex);
                fillShape(ex, dx + dt, dy + dt, dw - dt * 2.0f, dh - dt * 2.0f, Math.max(0.0f, dr - dt), fill);
            } else {
                // Outline only: draw just the ring so whatever is behind stays visible.
                strokeShape(ex, dx, dy, dw, dh, dr, dt, border);
            }
        } else if (hasFill) {
            fillShape(ex, dx, dy, dw, dh, dr, fill);
        }
        ex.pose().popMatrix();
    }

    /**
     * Rasterises the ring between the outer rounded rectangle and the same rectangle inset by
     * {@code t} (device pixels, pose already scaled). The ring is the outer shape minus the
     * inner shape, so nothing is painted inside it (needed for outline-only frames such as
     * swatch rims, selection outlines and hover rings). Rows straight through the middle are
     * collapsed into two vertical strips; only the corner rows are walked one by one.
     */
    private static void strokeShape(
            GuiGraphicsExtractor ex,
            float x,
            float y,
            float w,
            float h,
            float r,
            float t,
            int color
    ) {
        float x1 = x + w;
        float y1 = y + h;
        float ix = x + t;
        float iy = y + t;
        float ix1 = x1 - t;
        float iy1 = y1 - t;
        float iw = ix1 - ix;
        float ih = iy1 - iy;
        float ir = Math.max(0.0f, r - t);
        if (iw <= 0.01f || ih <= 0.01f) {
            // No hole: the whole rounded rectangle is border.
            fillShape(ex, x, y, w, h, r, color);
            return;
        }
        int rowStart = (int) Math.floor(y);
        int rowEnd = (int) Math.ceil(y1);

        // Rows where both the outer and the inner rectangle have zero corner inset and full
        // vertical coverage: the ring there is exactly two straight strips.
        float straightTop = Math.max(Math.max(y, iy), Math.max(y + r, iy + ir));
        float straightBottom = Math.min(Math.min(y1, iy1), Math.min(y1 - r, iy1 - ir));
        int bandTop = Math.max(rowStart, Math.min(rowEnd, (int) Math.ceil(straightTop)));
        int bandBottom = Math.max(bandTop, Math.min(rowEnd, (int) Math.floor(straightBottom)));
        if (bandBottom > bandTop) {
            fillStrip(ex, x, ix, bandTop, bandBottom, color);
            fillStrip(ex, ix1, x1, bandTop, bandBottom, color);
        }

        // Corner and vertical-edge rows above and below the straight band.
        strokeRows(ex, x, y, x1, y1, r, ix, iy, ix1, iy1, ir, rowStart, bandTop, color);
        if (bandBottom < rowEnd) {
            strokeRows(ex, x, y, x1, y1, r, ix, iy, ix1, iy1, ir, bandBottom, rowEnd, color);
        }
    }

    /** Per-row part of {@link #strokeShape} for the rows outside the straight middle band. */
    private static void strokeRows(
            GuiGraphicsExtractor ex,
            float x,
            float y,
            float x1,
            float y1,
            float r,
            float ix,
            float iy,
            float ix1,
            float iy1,
            float ir,
            int fromRow,
            int toRow,
            int color
    ) {
        int baseAlpha = color >>> 24;
        int rgb = color & 0xFFFFFF;
        Run left = new Run();
        Run right = new Run();
        for (int ry = fromRow; ry < toRow; ry++) {
            float vO = rowCover(y, y1, ry);
            if (vO <= 0.0f) {
                continue;
            }
            float insO = rowInset(y, y1, r, ry);
            if (Float.isNaN(insO)) {
                continue;
            }
            float oxl = x + insO;
            float oxr = x1 - insO;
            if (oxr <= oxl) {
                continue;
            }
            float vI = 0.0f;
            float ixl = 0.0f;
            float ixr = 0.0f;
            boolean innerRow = false;
            float v = rowCover(iy, iy1, ry);
            if (v > 0.0f) {
                float insI = rowInset(iy, iy1, ir, ry);
                if (!Float.isNaN(insI)) {
                    float l = ix + insI;
                    float rr = ix1 - insI;
                    if (rr > l) {
                        vI = v;
                        ixl = l;
                        ixr = rr;
                        innerRow = true;
                    }
                }
            }
            if (!innerRow) {
                // Top / bottom band of the ring: the full outer span.
                left.flush(ex);
                right.flush(ex);
                fillSnappedRow(ex, Math.round(oxl), Math.round(oxr), ry, vO, baseAlpha, rgb);
                continue;
            }
            if (vI >= vO - 0.0005f) {
                // Row fully inside the inner rect vertically: only the two side strips remain.
                int l0 = Math.round(oxl);
                int l1 = Math.round(ixl);
                int r0 = Math.round(ixr);
                int r1 = Math.round(oxr);
                if (vO >= 0.997f) {
                    left.add(ex, l0, l1, ry, color);
                    right.add(ex, r0, r1, ry, color);
                } else {
                    left.flush(ex);
                    right.flush(ex);
                    fillSnappedRow(ex, l0, l1, ry, vO, baseAlpha, rgb);
                    fillSnappedRow(ex, r0, r1, ry, vO, baseAlpha, rgb);
                }
                continue;
            }
            // Row where the inner rect only partly covers the pixel height: per-pixel difference
            // (only happens when the inner edges fall between device rows).
            left.flush(ex);
            right.flush(ex);
            int pStart = (int) Math.floor(oxl);
            int pEnd = (int) Math.ceil(oxr);
            for (int px = pStart; px < pEnd; px++) {
                float cov = vO * spanCover(px, oxl, oxr) - vI * spanCover(px, ixl, ixr);
                if (cov > 0.003f) {
                    drawPixel(ex, px, ry, color, Math.min(1.0f, cov));
                }
            }
        }
        left.flush(ex);
        right.flush(ex);
    }

    /** Vertical share of pixel row {@code ry} covered by the span {@code [y, y1]}. */
    private static float rowCover(float y, float y1, int ry) {
        return Math.min(ry + 1.0f, y1) - Math.max(ry, y);
    }

    /** Horizontal share of pixel column {@code px} covered by {@code [xl, xr]}. */
    private static float spanCover(int px, float xl, float xr) {
        return Math.max(0.0f, Math.min(px + 1.0f, xr) - Math.max(px, xl));
    }

    /**
     * Horizontal inset of a rounded rectangle on pixel row {@code ry} (sampled at the centre of
     * the row's visible part, like the fill rasteriser), or {@code NaN} when the row falls
     * outside the corner circles.
     */
    private static float rowInset(float y, float y1, float r, int ry) {
        if (r <= 0.0f) {
            return 0.0f;
        }
        float top = Math.max(ry, y);
        float bottom = Math.min(ry + 1.0f, y1);
        float yc = (top + bottom) * 0.5f;
        float dy = 0.0f;
        if (yc < y + r) {
            dy = (y + r) - yc;
        } else if (yc > y1 - r) {
            dy = yc - (y1 - r);
        }
        if (dy <= 0.0f) {
            return 0.0f;
        }
        if (dy >= r) {
            return Float.NaN;
        }
        return r - (float) Math.sqrt(r * r - dy * dy);
    }

    /**
     * Draws an anti-aliased line segment with rounded ends (used for the small vector icons).
     * Coordinates and thickness are in current-pose GUI units.
     *
     * <p>Drawn as a capsule: the pose is moved to the segment's midpoint and rotated along the
     * line, then the capsule is filled as a pill-shaped rounded box. That is a handful of
     * quads instead of the per-pixel coverage fills a per-pixel distance test would emit.</p>
     */
    public static void segment(
            GuiGraphicsExtractor ex,
            float x1,
            float y1,
            float x2,
            float y2,
            float thickness,
            int color
    ) {
        if ((color >>> 24) == 0 || thickness <= 0.0f) {
            return;
        }
        nextLayer(ex);
        float ps = pixelScale();
        float dx = (x2 - x1) * ps;
        float dy = (y2 - y1) * ps;
        float len = (float) Math.sqrt(dx * dx + dy * dy);
        float half = Math.max(0.5f, thickness * ps * 0.5f);
        ex.pose().pushMatrix();
        ex.pose().translate((x1 + x2) * 0.5f, (y1 + y2) * 0.5f);
        if (len > 0.0001f) {
            ex.pose().rotate((float) Math.atan2(dy, dx));
        }
        ex.pose().scale(1.0f / ps, 1.0f / ps);
        fillShape(ex, -len * 0.5f - half, -half, len + half * 2.0f, half * 2.0f, half, color);
        ex.pose().popMatrix();
    }

    /**
     * Rasterises one rounded rectangle in device pixels (the pose is already scaled so one unit
     * is one framebuffer pixel at GUI scale 1). The straight middle collapses into one quad per
     * straight edge; the top and bottom corner bands are walked row by row with a single
     * whole-pixel span per row, merging neighbouring rows that share the same span.
     */
    private static void fillShape(
            GuiGraphicsExtractor ex,
            float x,
            float y,
            float w,
            float h,
            float r,
            int color
    ) {
        float x1 = x + w;
        float y1 = y + h;
        int rowStart = (int) Math.floor(y);
        int rowEnd = (int) Math.ceil(y1);
        int bandTop = Math.max(rowStart, Math.min(rowEnd, (int) Math.ceil(y + r)));
        int bandBottom = Math.max(bandTop, Math.min(rowEnd, (int) Math.floor(y1 - r)));
        fillCurveRows(ex, x, y, x1, y1, r, rowStart, bandTop, color);
        if (bandBottom > bandTop) {
            // Straight middle band: every row is the full width, so draw it as one tall strip
            // (plus alpha-scaled columns for any fractional left / right edge).
            fillStrip(ex, x, x1, bandTop, bandBottom, color);
        }
        if (bandBottom < rowEnd) {
            fillCurveRows(ex, x, y, x1, y1, r, bandBottom, rowEnd, color);
        }
    }

    /** Top or bottom corner band of {@link #fillShape}: one merged span per device row. */
    private static void fillCurveRows(
            GuiGraphicsExtractor ex,
            float x,
            float y,
            float x1,
            float y1,
            float r,
            int fromRow,
            int toRow,
            int color
    ) {
        int baseAlpha = color >>> 24;
        int rgb = color & 0xFFFFFF;
        Run run = new Run();
        for (int ry = fromRow; ry < toRow; ry++) {
            float top = Math.max(ry, y);
            float bottom = Math.min(ry + 1.0f, y1);
            float vCover = bottom - top;
            if (vCover <= 0.0f) {
                continue;
            }
            float yc = (top + bottom) * 0.5f;
            float dy = 0.0f;
            if (yc < y + r) {
                dy = (y + r) - yc;
            } else if (yc > y1 - r) {
                dy = yc - (y1 - r);
            }
            float inset = 0.0f;
            if (dy > 0.0f) {
                if (dy >= r) {
                    continue;
                }
                inset = r - (float) Math.sqrt(r * r - dy * dy);
            }
            int l = Math.round(x + inset);
            int rr = Math.round(x1 - inset);
            if (rr <= l) {
                continue;
            }
            if (vCover >= 0.997f) {
                run.add(ex, l, rr, ry, color);
            } else {
                run.flush(ex);
                int alpha = clampAlpha(baseAlpha * vCover);
                if (alpha > 0) {
                    ex.fill(l, ry, rr, ry + 1, (alpha << 24) | rgb);
                }
            }
        }
        run.flush(ex);
    }

    /**
     * Fills the device-pixel rectangle {@code [xl, xr] x [y0, y1)} with whole-pixel quads plus
     * alpha-scaled columns for fractional left / right edges.
     */
    private static void fillStrip(
            GuiGraphicsExtractor ex,
            float xl,
            float xr,
            int y0,
            int y1,
            int color
    ) {
        if (y1 <= y0 || xr <= xl) {
            return;
        }
        int baseAlpha = color >>> 24;
        int rgb = color & 0xFFFFFF;
        int fullL = (int) Math.ceil(xl);
        int fullR = (int) Math.floor(xr);
        if (fullR > fullL) {
            ex.fill(fullL, y0, fullR, y1, color);
            fillColumn(ex, fullL - 1, y0, y1, baseAlpha, rgb, fullL - xl);
            fillColumn(ex, fullR, y0, y1, baseAlpha, rgb, xr - fullR);
            return;
        }
        // Narrower than two pixels: at most a fractional column, some whole ones and another partial.
        int p0 = (int) Math.floor(xl);
        int p1 = (int) Math.floor(xr);
        if (p0 == p1) {
            fillColumn(ex, p0, y0, y1, baseAlpha, rgb, xr - xl);
            return;
        }
        fillColumn(ex, p0, y0, y1, baseAlpha, rgb, p0 + 1.0f - xl);
        if (p1 > p0 + 1) {
            ex.fill(p0 + 1, y0, p1, y1, color);
        }
        float last = xr - p1;
        if (last > 0.003f) {
            fillColumn(ex, p1, y0, y1, baseAlpha, rgb, last);
        }
    }

    /** One fractional device-pixel column whose alpha is scaled by its horizontal coverage. */
    private static void fillColumn(
            GuiGraphicsExtractor ex,
            int px,
            int y0,
            int y1,
            int baseAlpha,
            int rgb,
            float coverage
    ) {
        if (coverage <= 0.003f) {
            return;
        }
        int alpha = clampAlpha(baseAlpha * Math.min(1.0f, coverage));
        if (alpha > 0) {
            ex.fill(px, y0, px + 1, y1, (alpha << 24) | rgb);
        }
    }

    /** One corner row span, faded by the row's vertical coverage. */
    private static void fillSnappedRow(
            GuiGraphicsExtractor ex,
            int l,
            int r,
            int ry,
            float vCover,
            int baseAlpha,
            int rgb
    ) {
        if (r <= l) {
            return;
        }
        int alpha = vCover >= 0.997f ? baseAlpha : clampAlpha(baseAlpha * vCover);
        if (alpha > 0) {
            ex.fill(l, ry, r, ry + 1, (alpha << 24) | rgb);
        }
    }

    /** One device pixel whose alpha is scaled by its geometric coverage (0..1). */
    private static void drawPixel(GuiGraphicsExtractor ex, int px, int py, int color, float coverage) {
        if (coverage <= 0.003f) {
            return;
        }
        int alpha = clampAlpha((color >>> 24) * Math.min(1.0f, coverage));
        if (alpha > 0) {
            ex.fill(px, py, px + 1, py + 1, (alpha << 24) | (color & 0xFFFFFF));
        }
    }

    private static int clampAlpha(float value) {
        return Math.max(0, Math.min(255, Math.round(value)));
    }

    /**
     * Accumulates consecutive device rows that share the same pixel span (same colour) into a
     * single quad, so an arc corner costs one fill per run of rows instead of one per row.
     */
    private static final class Run {
        private int l;
        private int r;
        private int y0;
        private int y1;
        private int color;
        private boolean active;

        void add(GuiGraphicsExtractor ex, int l, int r, int ry, int color) {
            if (r <= l) {
                flush(ex);
                return;
            }
            if (active && this.l == l && this.r == r && y1 == ry && this.color == color) {
                y1 = ry + 1;
                return;
            }
            flush(ex);
            this.l = l;
            this.r = r;
            this.y0 = ry;
            this.y1 = ry + 1;
            this.color = color;
            active = true;
        }

        void flush(GuiGraphicsExtractor ex) {
            if (active) {
                ex.fill(l, y0, r, y1, color);
                active = false;
            }
        }
    }
}
