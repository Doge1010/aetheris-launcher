package dev.aetheris.client.gui;

import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphicsExtractor;

/**
 * Small immediate-mode drawing helpers shared by the in-game Aetheris menu screens.
 * The screens are completely custom drawn (no vanilla widgets) so they look the same
 * across Minecraft versions and stay independent of vanilla layout changes.
 *
 * <p>Theme: dark navy translucent panels, rounded cards and the Aetheris blue accent
 * (pressed keys, active pills, switches and sliders use the same blue as the HUD).</p>
 */
final class Ui {
    static final int PANEL_BG = 0xF5141824;
    static final int PANEL_HEADER = 0xFF1A2030;
    static final int PANEL_INNER = 0xFF111622;
    static final int SIDEBAR_BG = 0xF5111520;
    static final int ROW_BG = 0xFF1A2030;
    static final int ROW_HOVER = 0xFF232C41;
    static final int ROW_SELECTED = 0xFF1E2E54;
    static final int FIELD_BG = 0xFF10141F;
    static final int FIELD_HOVER = 0xFF1A2234;
    static final int BORDER = 0xFF2C3854;
    static final int BORDER_SOFT = 0xFF1F2739;
    static final int TEXT = 0xFFF3F6FD;
    static final int TEXT_DIM = 0xFFB3BCD2;
    static final int MUTED = 0xFF7C87A2;
    /** Aetheris blue: the client accent used by HUD and menu alike. */
    static final int ACCENT = 0xFF3D7BFF;
    static final int ACCENT_HOVER = 0xFF6EA0FF;
    static final int ACCENT_DIM = 0xFF2A4C9F;
    static final int GREEN = 0xFF4ADE80;
    static final int AMBER = 0xFFFBBF4C;
    static final int RED = 0xFFFF6B7D;
    static final int ON_ACCENT = 0xFFFFFFFF;
    static final int ACCENT_TINT = 0x333D7BFF;

    /** Toggle switch metrics (GUI pixels). */
    static final int SWITCH_W = 16;
    static final int SWITCH_H = 8;

    /** Preset text colours offered by the in-game menu (same hex format as the JSON config). */
    static final String[] COLOR_PRESETS = {
            "#ffffff", "#000000", "#ff5555", "#ffaa00", "#ffff55",
            "#55ff55", "#55ffff", "#3d7bff", "#ff55ff"
    };

    private Ui() {}

    static void fill(GuiGraphicsExtractor ex, int x1, int y1, int x2, int y2, int color) {
        if (x2 > x1 && y2 > y1) {
            Shapes.nextLayer(ex);
            ex.fill(x1, y1, x2, y2, color);
        }
    }

    /** One-pixel rectangular outline in its own layer so it never gets reordered under fills. */
    static void outline(GuiGraphicsExtractor ex, int x, int y, int w, int h, int color) {
        if (w > 0 && h > 0) {
            Shapes.nextLayer(ex);
            ex.outline(x, y, w, h, color);
        }
    }

    static void frame(GuiGraphicsExtractor ex, int x, int y, int w, int h, int fill, int border) {
        fill(ex, x, y, x + w, y + h, fill);
        outline(ex, x, y, w, h, border);
    }

    // ------------------------------------------------------------------
    // Rounded shapes (Lunar-style panels, cards, pills and switches)
    // ------------------------------------------------------------------

    /**
     * Rounded rectangle with an optional rounded border of {@code thickness} px. Delegates to
     * the anti-aliased {@link Shapes#roundedBox} rasteriser, so every panel, card, pill, switch
     * and button in the menu has smooth corners at native screen resolution. The fill may be
     * translucent: the border ring is drawn first and the inset fill after, so the fill blends
     * with whatever is behind the shape.
     */
    static void roundedFrame(
            GuiGraphicsExtractor ex,
            int x,
            int y,
            int w,
            int h,
            int radius,
            int fill,
            int border,
            int thickness
    ) {
        Shapes.roundedBox(ex, x, y, w, h, radius, fill, border, thickness);
    }

    /** Pill toggle switch (blue when on, grey when off). */
    static void drawSwitch(GuiGraphicsExtractor ex, int x, int y, boolean on, boolean active, boolean hover) {
        int track;
        if (!active) {
            track = 0xFF1E2536;
        } else if (on) {
            track = hover ? ACCENT_HOVER : ACCENT;
        } else {
            track = hover ? 0xFF2C3650 : 0xFF242C40;
        }
        roundedFrame(ex, x, y, SWITCH_W, SWITCH_H, SWITCH_H / 2, track, 0, 0);
        int knob = 6;
        int kx = on ? x + SWITCH_W - knob - 1 : x + 1;
        int ky = y + 1;
        int knobColor = !active ? 0xFF5D6880 : (on ? 0xFFFFFFFF : 0xFF93A0BC);
        roundedFrame(ex, kx, ky, knob, knob, knob / 2, knobColor, 0, 0);
    }

    /** Generous hit area around a toggle switch's track. */
    static boolean switchHit(double mx, double my, int x, int y) {
        return inRect(mx, my, x - 2, y - 4, SWITCH_W + 4, SWITCH_H + 8);
    }

    static void text(GuiGraphicsExtractor ex, Font font, String s, int x, int y, int color) {
        Shapes.nextLayer(ex);
        ex.text(font, s, x, y, color, false);
    }

    static void textShadow(GuiGraphicsExtractor ex, Font font, String s, int x, int y, int color) {
        Shapes.nextLayer(ex);
        ex.text(font, s, x, y, color, true);
    }

    static void textCentered(GuiGraphicsExtractor ex, Font font, String s, int cx, int y, int color) {
        text(ex, font, s, cx - font.width(s) / 2, y, color);
    }

    static boolean inRect(double mx, double my, int x, int y, int w, int h) {
        return mx >= x && mx < x + w && my >= y && my < y + h;
    }

    static int clamp(int value, int min, int max) {
        return Math.max(min, Math.min(max, value));
    }

    static float clamp(float value, float min, float max) {
        return Math.max(min, Math.min(max, value));
    }

    /** Truncates {@code s} with ASCII dots so it never draws wider than {@code maxWidth}. */
    static String fit(Font font, String s, int maxWidth) {
        if (s == null) {
            return "";
        }
        if (maxWidth <= 0) {
            return "";
        }
        if (font.width(s) <= maxWidth) {
            return s;
        }
        String cut = font.plainSubstrByWidth(s, Math.max(0, maxWidth - 6));
        return cut + "..";
    }

    // ------------------------------------------------------------------
    // Controls. Their rectangles are computed the same way while drawing
    // and while hit-testing so clicks always line up with what is shown.
    // ------------------------------------------------------------------

    static final int STEP_BTN = 13;

    static boolean stepperMinusHit(double mx, double my, int x, int y, int totalW, int h) {
        return inRect(mx, my, x, y, STEP_BTN, h);
    }

    static boolean stepperPlusHit(double mx, double my, int x, int y, int totalW, int h) {
        return inRect(mx, my, x + totalW - STEP_BTN, y, STEP_BTN, h);
    }

    static void drawStepper(
            GuiGraphicsExtractor ex,
            Font font,
            int x,
            int y,
            int totalW,
            int h,
            String value,
            double mx,
            double my,
            boolean active
    ) {
        boolean minusHover = active && stepperMinusHit(mx, my, x, y, totalW, h);
        boolean plusHover = active && stepperPlusHit(mx, my, x, y, totalW, h);
        int fg = active ? TEXT : MUTED;
        roundedFrame(ex, x, y, totalW, h, 3, active ? FIELD_BG : 0xFF12151E, active ? BORDER : BORDER_SOFT, 1);
        if (minusHover) {
            fill(ex, x + 1, y + 1, x + STEP_BTN, y + h - 1, FIELD_HOVER);
        }
        if (plusHover) {
            fill(ex, x + totalW - STEP_BTN, y + 1, x + totalW - 1, y + h - 1, FIELD_HOVER);
        }
        textCentered(ex, font, "-", x + STEP_BTN / 2, y + (h - 8) / 2, minusHover ? ACCENT_HOVER : fg);
        textCentered(ex, font, "+", x + totalW - STEP_BTN / 2, y + (h - 8) / 2, plusHover ? ACCENT_HOVER : fg);
        textCentered(ex, font, value, x + totalW / 2, y + (h - 8) / 2, active ? TEXT : MUTED);
    }

    // Slider bar: a thin track with a round draggable knob, used for the crosshair size.

    /** Generous hit area around the track so the bar is easy to grab. */
    static boolean sliderHit(double mx, double my, int x, int y, int w, int h) {
        return inRect(mx, my, x - 2, y - 4, w + 4, h + 8);
    }

    /** Progress (0..1) along the track for the mouse x position. */
    static float sliderProgress(double mx, int x, int w) {
        if (w <= 1) {
            return 0.0f;
        }
        return clamp((float) ((mx - x) / (w - 1.0)), 0.0f, 1.0f);
    }

    static void drawSlider(
            GuiGraphicsExtractor ex,
            int x,
            int y,
            int w,
            int h,
            float progress,
            double mx,
            double my,
            boolean active
    ) {
        float p = clamp(progress, 0.0f, 1.0f);
        int knobX = x + Math.round(p * Math.max(0, w - 1));
        boolean hover = active && sliderHit(mx, my, x, y, w, h);
        int cy = y + h / 2;
        int trackH = 3;
        int trackY = cy - 1;
        roundedFrame(ex, x, trackY, w, trackH, 1, active ? 0xFF1A2234 : 0xFF151A27, 0, 0);
        if (knobX > x) {
            roundedFrame(ex, x, trackY, Math.max(1, knobX - x), trackH, 1, active ? ACCENT : ACCENT_DIM, 0, 0);
        }
        int kd = 7;
        int kx = clamp(knobX - kd / 2, x - 2, x + w - kd + 2);
        int ky = cy - kd / 2;
        int knobFill = active ? (hover ? 0xFFFFFFFF : 0xFFDCE6FF) : 0xFF5D6880;
        roundedFrame(ex, kx, ky, kd, kd, kd / 2, knobFill, hover ? ACCENT_HOVER : 0, hover ? 1 : 0);
    }

    static void drawCheckbox(GuiGraphicsExtractor ex, int x, int y, boolean checked, boolean disabled) {
        if (checked) {
            roundedFrame(ex, x, y, 8, 8, 2, disabled ? MUTED : ACCENT, 0, 0);
            // Small white tick drawn from two rectangles.
            fill(ex, x + 2, y + 4, x + 4, y + 6, 0xFFFFFFFF);
            fill(ex, x + 4, y + 2, x + 6, y + 5, 0xFFFFFFFF);
        } else {
            roundedFrame(ex, x, y, 8, 8, 2, 0, disabled ? BORDER_SOFT : 0xFF4A5670, 1);
        }
    }

    static void drawButton(
            GuiGraphicsExtractor ex,
            Font font,
            String label,
            int x,
            int y,
            int w,
            int h,
            double mx,
            double my,
            boolean primary,
            boolean disabled
    ) {
        boolean hover = !disabled && inRect(mx, my, x, y, w, h);
        int bg;
        int border;
        if (primary) {
            bg = disabled ? ACCENT_DIM : (hover ? ACCENT_HOVER : ACCENT);
            border = disabled ? ACCENT_DIM : (hover ? 0xFFB9D1FF : ACCENT);
        } else {
            bg = hover ? ROW_HOVER : ROW_BG;
            border = disabled ? BORDER_SOFT : (hover ? ACCENT : BORDER);
        }
        roundedFrame(ex, x, y, w, h, 4, bg, border, 1);
        int fg;
        if (primary) {
            fg = disabled ? TEXT_DIM : ON_ACCENT;
        } else {
            fg = disabled ? MUTED : (hover ? TEXT : TEXT_DIM);
        }
        textCentered(ex, font, fit(font, label, w - 4), x + w / 2, y + (h - 9) / 2 + 1, fg);
    }

    /** Colour swatches row. Returns the swatch width (including gap) or 0 when they do not fit. */
    static int swatchStep(int availableWidth) {
        if (availableWidth < COLOR_PRESETS.length * 6 + (COLOR_PRESETS.length - 1)) {
            return 0;
        }
        int step = availableWidth / COLOR_PRESETS.length;
        return Math.min(12, Math.max(6, step));
    }

    static int swatchSize(int step) {
        if (step >= 11) {
            return 10;
        }
        return step >= 8 ? 8 : 6;
    }

    static int swatchX(int x, int step, int index) {
        return x + index * step;
    }

    static void drawSwatches(
            GuiGraphicsExtractor ex,
            int x,
            int y,
            int step,
            String selectedHex,
            double mx,
            double my,
            boolean active
    ) {
        if (step <= 0) {
            return;
        }
        int size = swatchSize(step);
        String selected = normalizeHex(selectedHex);
        for (int i = 0; i < COLOR_PRESETS.length; i++) {
            String hex = COLOR_PRESETS[i];
            int sx = swatchX(x, step, i);
            int rgb = 0xFFFFFF;
            try {
                rgb = Integer.parseInt(hex.substring(1), 16) & 0xFFFFFF;
            } catch (NumberFormatException ignored) {
                // keep white
            }
            int alpha = active ? 0xFF : 0x80;
            roundedFrame(ex, sx, y, size, size, 2, (alpha << 24) | rgb, 0, 0);
            boolean isSelected = normalizeHex(hex).equals(selected);
            boolean hover = active && inRect(mx, my, sx, y, size, size);
            // Very dark swatches (black) get a light rim so they stay visible on the dark panels.
            int lum = (((rgb >> 16) & 0xFF) * 30 + ((rgb >> 8) & 0xFF) * 59 + (rgb & 0xFF) * 11) / 100;
            if (isSelected) {
                roundedFrame(ex, sx - 1, y - 1, size + 2, size + 2, 3, 0, active ? TEXT : MUTED, 1);
            } else if (hover) {
                roundedFrame(ex, sx, y, size, size, 2, 0, TEXT, 1);
            } else {
                roundedFrame(ex, sx, y, size, size, 2, 0, lum < 40 ? 0x73FFFFFF : 0x66000000, 1);
            }
        }
    }

    static String normalizeHex(String hex) {
        if (hex == null) {
            return "#ffffff";
        }
        String clean = hex.trim().toLowerCase(java.util.Locale.ROOT);
        return clean.startsWith("#") ? clean : "#" + clean;
    }

    /** Accent-coloured text (used for active tabs, selected favourites and key labels). */
    static void textAccent(GuiGraphicsExtractor ex, Font font, String s, int x, int y) {
        text(ex, font, s, x, y, ACCENT_HOVER);
    }
}
