package dev.aetheris.client.hud;

import dev.aetheris.client.AetherisClientMod;
import dev.aetheris.client.config.ClientConfig;
import dev.aetheris.client.gui.AetherisMenuScreen;
import dev.aetheris.client.gui.HudEditorScreen;
import dev.aetheris.client.gui.Shapes;
import net.fabricmc.fabric.api.client.rendering.v1.hud.HudElement;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.GuiPipeline;
import net.minecraft.client.gui.Hud;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.resources.Identifier;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.item.ItemStack;

import java.time.LocalDate;
import java.time.LocalTime;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Draws every enabled HUD widget plus the optional custom crosshair in a Lunar-inspired
 * frosted dark glass aesthetic.
 */
public final class HudRenderer implements HudElement {
    public static final HudRenderer INSTANCE = new HudRenderer();

    private HudRenderer() {}

    private static final EquipmentSlot[] ARMOR_SLOTS = {
            EquipmentSlot.HEAD, EquipmentSlot.CHEST, EquipmentSlot.LEGS, EquipmentSlot.FEET
    };
    private static final DateTimeFormatter DATE_FMT = DateTimeFormatter.ofPattern("MM/dd/yyyy", Locale.ROOT);

    /** Minecraft font cap-height is 7 px; using 10 px step gives balanced vertical rhythm. */
    private static final int GLYPH_H = 7;
    private static final int LINE_STEP = 10;

    /** Lunar-proportioned keystrokes metrics (before widget scale). */
    private static final int KEY_SIZE = 20;
    private static final int KEY_GAP = 2;
    private static final int KEY_SECTION_GAP = 3;
    private static final int KEY_MOUSE_H = 21;
    private static final int KEY_SPACE_H = 11;
    private static final int KEY_CPS_H = 11;
    private static final int KEY_ROWS_WIDTH = KEY_SIZE * 3 + KEY_GAP * 2;
    private static final int KEY_BG_RGB = 0x0B0D12;
    private static final int CLIENT_ACCENT_RGB = 0x3D7BFF;

    /** Smooth keycap press animation (0..1 per key id). */
    private static final ConcurrentHashMap<String, Float> KEY_ANIM = new ConcurrentHashMap<>();
    private static long lastKeyAnimMillis = System.currentTimeMillis();

    /** Represents one rich row inside a widget (optional item/effect icon + left/right text). */
    private record HudRow(
            String text,
            String rightText,
            int customColor,
            ItemStack itemIcon,
            Identifier effectSprite,
            String subText
    ) {
        static HudRow plain(String text) {
            return new HudRow(text, null, -1, ItemStack.EMPTY, null, null);
        }

        static HudRow colored(String text, int rgb) {
            return new HudRow(text, null, rgb, ItemStack.EMPTY, null, null);
        }

        static HudRow split(String left, String right) {
            return new HudRow(left, right, -1, ItemStack.EMPTY, null, null);
        }

        static HudRow withItem(ItemStack stack, String text, int rgb) {
            return new HudRow(text, null, rgb, stack, null, null);
        }

        static HudRow withEffect(Identifier sprite, String title, String timer, int rgb) {
            return new HudRow(title, null, rgb, ItemStack.EMPTY, sprite, timer);
        }
    }

    @Override
    public void extractRenderState(GuiGraphicsExtractor extractor) {
        Minecraft client = Minecraft.getInstance();
        if (client.player == null || client.getDebugOverlay().showDebugScreen()) {
            return;
        }
        Screen screen = client.gui.screen();
        if (screen instanceof AetherisMenuScreen || screen instanceof HudEditorScreen) {
            return;
        }

        ClientConfig config = AetherisClientMod.getConfig();
        if (!config.enabled) {
            return;
        }
        ClientConfig.HudProfile profile = config.profileForCurrentServer();
        if (profile != null && profile.widgets != null) {
            for (Map.Entry<String, ClientConfig.HudWidget> entry : profile.widgets.entrySet()) {
                ClientConfig.HudWidget widget = entry.getValue();
                if (widget == null || !widget.enabled) {
                    continue;
                }
                renderWidget(extractor, client, config, entry.getKey(), widget, false, 1.0f);
            }
        }

        if (config.pvp.customCrosshair && client.options.getCameraType().isFirstPerson()) {
            drawCrosshair(extractor, extractor.guiWidth() / 2, extractor.guiHeight() / 2, config.pvp, 1.0f);
        }
    }

    // ------------------------------------------------------------------
    // Styling helpers
    // ------------------------------------------------------------------

    public static float textScaleOf(ClientConfig.HudWidget widget) {
        if (widget == null || !Float.isFinite(widget.textScale) || widget.textScale <= 0.0f) {
            return 1.0f;
        }
        return Math.max(ClientConfig.TEXT_MIN_SCALE, Math.min(ClientConfig.TEXT_MAX_SCALE, widget.textScale));
    }

    public static float scaleOf(ClientConfig.HudWidget widget) {
        if (widget == null || !Float.isFinite(widget.scale) || widget.scale <= 0.0f) {
            return 1.0f;
        }
        return Math.max(ClientConfig.WIDGET_MIN_SCALE, Math.min(ClientConfig.WIDGET_MAX_SCALE, widget.scale));
    }

    private static int paddingOf(ClientConfig.HudWidget widget) {
        return Math.max(0, Math.min(ClientConfig.MAX_PADDING, widget.padding));
    }

    private static int padXOf(ClientConfig.HudWidget widget) {
        int p = paddingOf(widget);
        return p == 0 ? 0 : p + 2;
    }

    private static int padYOf(ClientConfig.HudWidget widget) {
        int p = paddingOf(widget);
        return p == 0 ? 0 : Math.max(2, p - 1);
    }

    private static int radiusOf(ClientConfig.HudWidget widget) {
        return Math.max(0, Math.min(ClientConfig.MAX_RADIUS, widget.cornerRadius));
    }

    private static int borderThicknessOf(ClientConfig.HudWidget widget) {
        return Math.max(0, Math.min(ClientConfig.MAX_BORDER, widget.borderThickness));
    }

    private static int clampAlpha(float value) {
        return Math.max(0, Math.min(255, Math.round(value)));
    }

    public static void roundedBox(
            GuiGraphicsExtractor ex, int x, int y, int w, int h, int radius, int fill, int border, int thickness) {
        Shapes.roundedBox(ex, x, y, w, h, radius, fill, border, thickness);
    }

    public static int chromaRgb(long nowMillis, int index) {
        float hue = ((nowMillis % 5000L) / 5000.0f + index * 0.09f) % 1.0f;
        float h = hue * 6.0f;
        int sector = (int) h;
        float f = h - sector;
        float q = 1.0f - f;
        float r;
        float g;
        float b;
        switch (sector) {
            case 0 -> { r = 1.0f; g = f; b = 0.0f; }
            case 1 -> { r = q; g = 1.0f; b = 0.0f; }
            case 2 -> { r = 0.0f; g = 1.0f; b = f; }
            case 3 -> { r = 0.0f; g = q; b = 1.0f; }
            case 4 -> { r = f; g = 0.0f; b = 1.0f; }
            default -> { r = 1.0f; g = 0.0f; b = q; }
        }
        r = 0.35f + r * 0.65f;
        g = 0.35f + g * 0.65f;
        b = 0.35f + b * 0.65f;
        return (Math.round(r * 255.0f) << 16) | (Math.round(g * 255.0f) << 8) | Math.round(b * 255.0f);
    }

    // ------------------------------------------------------------------
    // Widget rendering
    // ------------------------------------------------------------------

    public static void renderWidget(
            GuiGraphicsExtractor extractor,
            Minecraft client,
            ClientConfig config,
            String id,
            ClientConfig.HudWidget widget,
            boolean preview,
            float dim
    ) {
        if (widget == null) {
            return;
        }
        if ("keystrokes".equals(id)) {
            renderKeystrokes(extractor, client, widget, dim);
            return;
        }

        List<HudRow> rows = formatModuleRows(id, client, config, widget, preview);
        if (rows == null || rows.isEmpty()) {
            return;
        }

        float ts = textScaleOf(widget);
        float scale = scaleOf(widget);
        int padX = padXOf(widget);
        int padY = padYOf(widget);

        int[] layout = measureRows(client, rows, ts);
        int contentW = layout[0];
        int contentH = layout[1];
        int width = contentW + padX * 2;
        int height = contentH + padY * 2;

        int fgAlpha = clampAlpha(255.0f * dim);

        int boxX = Math.round(widget.x);
        int boxY = Math.round(widget.y);
        drawBackdropCard(extractor, widget, boxX, boxY, width * scale, height * scale, scale, dim);

        long now = System.currentTimeMillis();
        int textRgb = parseHexRgb(widget.textColor, 0xFFFFFF);
        boolean shadow = widget.shadow();
        int align = widget.alignIndex();
        float contentScale = ts * scale;

        float cursorY = boxY + padY * scale;
        for (int i = 0; i < rows.size(); i++) {
            HudRow row = rows.get(i);
            int rowH = rowHeight(row);
            int rowW = rowWidth(client, row);
            int baseRgb = widget.chroma ? chromaRgb(now, i) : (row.customColor >= 0 ? row.customColor : textRgb);
            int softRgb = widget.chroma ? baseRgb : mixRgb(baseRgb, 0x94A3B8, 0.35f);

            float drawX = boxX + padX * scale;
            if (row.rightText == null && row.itemIcon.isEmpty() && row.effectSprite == null) {
                if (align == 1) {
                    drawX = boxX + ((width - rowW * ts) * 0.5f) * scale;
                } else if (align == 2) {
                    drawX = boxX + (width - padX - rowW * ts) * scale;
                }
            }

            extractor.pose().pushMatrix();
            extractor.pose().translate(drawX, cursorY);
            if (Math.abs(contentScale - 1.0f) > 0.001f) {
                extractor.pose().scale(contentScale, contentScale);
            }

            if (row.effectSprite != null) {
                extractor.blitSprite(GuiPipeline.TEXTURED, row.effectSprite, 0, 0, 14, 14,
                        (fgAlpha << 24) | 0xFFFFFF);
                extractor.text(client.font, row.text, 18, 0, baseRgb | (fgAlpha << 24), shadow);
                if (row.subText != null) {
                    extractor.text(client.font, row.subText, 18, 8,
                            mixRgb(textRgb, 0x94A3B8, 0.25f) | (fgAlpha << 24), shadow);
                }
            } else if (!row.itemIcon.isEmpty()) {
                extractor.pose().pushMatrix();
                extractor.pose().scale(0.75f, 0.75f);
                extractor.item(row.itemIcon, 0, 0);
                extractor.pose().popMatrix();
                extractor.text(client.font, row.text, 15, 2, baseRgb | (fgAlpha << 24), shadow);
            } else if (row.rightText != null) {
                drawStyledLine(extractor, client, row.text, 0, 0, baseRgb, softRgb, fgAlpha, shadow);
                int rw = client.font.width(row.rightText);
                int unscaledInnerW = Math.round(contentW / ts);
                int rx = Math.max(client.font.width(row.text) + 8, unscaledInnerW - rw);
                extractor.text(client.font, row.rightText, rx, 0,
                        mixRgb(baseRgb, 0x60A5FA, 0.25f) | (fgAlpha << 24), shadow);
            } else {
                drawStyledLine(extractor, client, row.text, 0, 0, baseRgb, softRgb, fgAlpha, shadow);
            }

            extractor.pose().popMatrix();
            cursorY += (rowH + (i + 1 < rows.size() ? 3 : 0)) * contentScale;
        }
    }

    /** Renders `"Label: Value"` with a softly dimmed prefix label and bright value. */
    /**
     * Look of one frosted card (or key tile): fill from the Backdrop colour/Opacity, the Border
     * colour/thickness when Border is above 0, otherwise the subtle translucent glass rim, and
     * corners from Radius. Shared by the FPS-style backdrop card and every Keystrokes key tile so
     * they look identical.
     */
    private record CardStyle(int fillRgb, int fillAlpha, int borderArgb, float borderWidth, float radius) {}

    private static CardStyle cardStyle(ClientConfig.HudWidget widget, float scale, float dim) {
        int bgRgb = parseHexRgb(widget.backgroundColor, KEY_BG_RGB);
        int borderRgb = parseHexRgb(widget.borderColor, 0xFFFFFF);
        boolean hasBg = widget.backdrop();
        int bgAlpha = hasBg ? clampAlpha(widget.backgroundOpacity * 255.0f * dim) : 0;
        int cfgBorder = borderThicknessOf(widget);

        // Lunar-style subtle frosted glass rim when backdrop is on and custom border is Off.
        int borderArgb;
        float borderWidth;
        if (cfgBorder > 0) {
            borderArgb = (clampAlpha(255.0f * dim) << 24) | borderRgb;
            borderWidth = cfgBorder * scale;
        } else if (hasBg && bgAlpha > 12) {
            borderArgb = (clampAlpha(0x26 * dim) << 24) | 0xFFFFFF;
            borderWidth = Math.max(0.75f, scale * 0.85f);
        } else {
            borderArgb = 0;
            borderWidth = 0.0f;
        }
        return new CardStyle(bgRgb, bgAlpha, borderArgb, borderWidth, radiusOf(widget) * scale);
    }

    /**
     * Draws the frosted rounded backdrop card shared by the text widgets (FPS, CPS, Coordinates
     * and the rest; Keystrokes draws no card — its key tiles use {@link #cardStyle} directly).
     */
    private static void drawBackdropCard(
            GuiGraphicsExtractor extractor,
            ClientConfig.HudWidget widget,
            float x,
            float y,
            float w,
            float h,
            float scale,
            float dim
    ) {
        CardStyle card = cardStyle(widget, scale, dim);
        Shapes.roundedBox(extractor, x, y, w, h, card.radius(),
                (card.fillAlpha() << 24) | card.fillRgb(), card.borderArgb(), card.borderWidth());
    }

    private static void drawStyledLine(
            GuiGraphicsExtractor ex,
            Minecraft client,
            String line,
            int x,
            int y,
            int valueRgb,
            int labelRgb,
            int alpha,
            boolean shadow
    ) {
        int colon = line.indexOf(": ");
        if (colon > 0 && colon + 2 < line.length()) {
            String prefix = line.substring(0, colon + 1);
            String rest = line.substring(colon + 1);
            ex.text(client.font, prefix, x, y, labelRgb | (alpha << 24), shadow);
            ex.text(client.font, rest, x + client.font.width(prefix), y, valueRgb | (alpha << 24), shadow);
            return;
        }
        ex.text(client.font, line, x, y, valueRgb | (alpha << 24), shadow);
    }

    private static int rowHeight(HudRow row) {
        if (row.effectSprite != null) return 15;
        if (!row.itemIcon.isEmpty()) return 12;
        return GLYPH_H;
    }

    private static int rowWidth(Minecraft client, HudRow row) {
        if (row.effectSprite != null) {
            int topW = client.font.width(row.text);
            int subW = row.subText == null ? 0 : client.font.width(row.subText);
            return 18 + Math.max(topW, subW);
        }
        if (!row.itemIcon.isEmpty()) {
            return 15 + client.font.width(row.text);
        }
        int leftW = client.font.width(row.text);
        if (row.rightText != null) {
            return leftW + 10 + client.font.width(row.rightText);
        }
        return leftW;
    }

    private static int[] measureRows(Minecraft client, List<HudRow> rows, float ts) {
        int maxW = 0;
        int totalH = 0;
        for (int i = 0; i < rows.size(); i++) {
            HudRow r = rows.get(i);
            maxW = Math.max(maxW, rowWidth(client, r));
            totalH += rowHeight(r);
            if (i + 1 < rows.size()) {
                totalH += 3;
            }
        }
        return new int[]{
                (int) Math.ceil(maxW * ts),
                (int) Math.ceil(totalH * ts)
        };
    }

    public static int[] widgetBounds(Minecraft client, ClientConfig config, String id, ClientConfig.HudWidget widget) {
        if (widget == null) {
            return new int[]{0, 0, 1, 1};
        }
        int unscaledWidth;
        int unscaledHeight;
        if ("keystrokes".equals(id)) {
            int pad = paddingOf(widget);
            unscaledWidth = KEY_ROWS_WIDTH + pad * 2;
            unscaledHeight = keystrokesHeight(widget) + pad * 2;
        } else {
            int padX = padXOf(widget);
            int padY = padYOf(widget);
            List<HudRow> rows = formatModuleRows(id, client, config, widget, true);
            if (rows == null || rows.isEmpty()) {
                float ts = textScaleOf(widget);
                unscaledWidth = 44 + padX * 2;
                unscaledHeight = (int) Math.ceil(GLYPH_H * ts) + padY * 2;
            } else {
                int[] m = measureRows(client, rows, textScaleOf(widget));
                unscaledWidth = m[0] + padX * 2;
                unscaledHeight = m[1] + padY * 2;
            }
        }
        float scale = scaleOf(widget);
        return new int[]{
                Math.round(widget.x),
                Math.round(widget.y),
                Math.max(1, Math.round(unscaledWidth * scale)),
                Math.max(1, Math.round(unscaledHeight * scale))
        };
    }

    private static int keystrokesKeysHeight(ClientConfig.HudWidget widget) {
        int h = KEY_SIZE + KEY_GAP + KEY_SIZE;
        if (widget.showsKeystrokesMouse()) {
            h += KEY_GAP + KEY_MOUSE_H;
        }
        if (widget.showsKeystrokesSpace()) {
            h += KEY_GAP + KEY_SPACE_H;
        }
        return h;
    }

    private static boolean keystrokesCpsStrip(ClientConfig.HudWidget widget) {
        return widget.showsKeystrokesCps() && !widget.showsKeystrokesMouse();
    }

    private static int keystrokesHeight(ClientConfig.HudWidget widget) {
        return keystrokesKeysHeight(widget) + (keystrokesCpsStrip(widget) ? KEY_SECTION_GAP + KEY_CPS_H : 0);
    }

    private static void renderKeystrokes(
            GuiGraphicsExtractor extractor,
            Minecraft client,
            ClientConfig.HudWidget widget,
            float dim
    ) {
        long now = System.currentTimeMillis();
        float dt = Math.max(0.001f, Math.min(0.1f, (now - lastKeyAnimMillis) / 1000.0f));
        lastKeyAnimMillis = now;

        int width = KEY_ROWS_WIDTH;
        boolean showCps = widget.showsKeystrokesCps();
        boolean showMouse = widget.showsKeystrokesMouse();
        boolean showSpace = widget.showsKeystrokesSpace();
        float ts = textScaleOf(widget);
        float scale = scaleOf(widget);
        int box = KEY_SIZE;
        int textRgb = parseHexRgb(widget.textColor, 0xFFFFFF);
        int pressRgb = widget.chroma ? chromaRgb(now, 0) : parseHexRgb(widget.pressColor, CLIENT_ACCENT_RGB);
        int labelRgb = widget.chroma ? pressRgb : (textRgb == 0xFFFFFF ? 0xF1F5F9 : textRgb);
        int textColor = labelRgb | (clampAlpha(255.0f * dim) << 24);
        boolean shadow = widget.shadow();

        float k = scale;
        float ox = Math.round(widget.x);
        float oy = Math.round(widget.y);
        int pad = paddingOf(widget);
        // Key tiles look exactly like the FPS widget's card: same Backdrop colour and Opacity,
        // same Border colour/thickness (or glass rim when Border is Off) and same Radius. There is
        // no card behind the grid — every tile paints that look itself.
        CardStyle card = cardStyle(widget, k, dim);
        float labelScale = ts * k;

        float originX = ox + pad * k;
        float originY = oy + pad * k;

        int secondRowY = box + KEY_GAP;
        float pW = stepKeyAnim("W", client.options.keyUp.isDown(), dt);
        float pA = stepKeyAnim("A", client.options.keyLeft.isDown(), dt);
        float pS = stepKeyAnim("S", client.options.keyDown.isDown(), dt);
        float pD = stepKeyAnim("D", client.options.keyRight.isDown(), dt);

        keycap(extractor, client, originX, originY + secondRowY * k, box * k, box * k, pA, "A", null,
                pressRgb, textColor, card, shadow, labelScale, dim);
        keycap(extractor, client, originX + (box + KEY_GAP) * k, originY + secondRowY * k, box * k, box * k, pS, "S", null,
                pressRgb, textColor, card, shadow, labelScale, dim);
        keycap(extractor, client, originX + (box + KEY_GAP) * 2 * k, originY + secondRowY * k, box * k, box * k, pD, "D", null,
                pressRgb, textColor, card, shadow, labelScale, dim);
        keycap(extractor, client, originX + (box + KEY_GAP) * k, originY, box * k, box * k, pW, "W", null,
                pressRgb, textColor, card, shadow, labelScale, dim);

        int rowY = secondRowY + box + KEY_GAP;

        if (showMouse) {
            int mouseWidth = (width - KEY_GAP) / 2;
            float pLmb = stepKeyAnim("LMB", client.options.keyAttack.isDown(), dt);
            float pRmb = stepKeyAnim("RMB", client.options.keyUse.isDown(), dt);
            String leftCps = showCps ? AetherisClientMod.getLeftCps() + " CPS" : null;
            String rightCps = showCps ? AetherisClientMod.getRightCps() + " CPS" : null;
            keycap(extractor, client, originX, originY + rowY * k, mouseWidth * k, KEY_MOUSE_H * k,
                    pLmb, "LMB", leftCps,
                    pressRgb, textColor, card, shadow, labelScale, dim);
            keycap(extractor, client, originX + (mouseWidth + KEY_GAP) * k, originY + rowY * k, mouseWidth * k, KEY_MOUSE_H * k,
                    pRmb, "RMB", rightCps,
                    pressRgb, textColor, card, shadow, labelScale, dim);
            rowY += KEY_MOUSE_H + KEY_GAP;
        }

        if (showSpace) {
            float pSpace = stepKeyAnim("SPACE", client.options.keyJump.isDown(), dt);
            keycapSpace(extractor, originX, originY + rowY * k, width * k, KEY_SPACE_H * k,
                    pSpace, pressRgb, textColor, card, dim);
            rowY += KEY_SPACE_H + KEY_GAP;
        }

        if (keystrokesCpsStrip(widget)) {
            int cpsY = rowY;
            String cpsLine = AetherisClientMod.getLeftCps() + " | " + AetherisClientMod.getRightCps() + " CPS";
            drawCenteredText(extractor, client, cpsLine,
                    originX + width / 2.0f * k, originY + (cpsY + KEY_CPS_H / 2.0f) * k,
                    textColor, shadow, labelScale * 0.9f);
        }
    }

    private static float stepKeyAnim(String key, boolean down, float dt) {
        float prev = KEY_ANIM.getOrDefault(key, 0.0f);
        float target = down ? 1.0f : 0.0f;
        float speed = down ? 18.0f : 11.0f;
        float next = prev + (target - prev) * Math.min(1.0f, dt * speed);
        if (Math.abs(next - target) < 0.01f) {
            next = target;
        }
        KEY_ANIM.put(key, next);
        return next;
    }

    private static void keycap(
            GuiGraphicsExtractor extractor,
            Minecraft client,
            float x,
            float y,
            float width,
            float height,
            float pressAmount,
            String label,
            String subLabel,
            int pressRgb,
            int idleTextColor,
            CardStyle card,
            boolean shadow,
            float textScale,
            float dim
    ) {
        // FPS-card-styled key tile: the fill blends from the card's frosted fill toward the press
        // colour while the key is held; the glass rim/border and label colour stay constant.
        int faceRgbMix = mixRgb(card.fillRgb(), pressRgb, pressAmount);
        int faceAlpha = Math.round(card.fillAlpha() + (clampAlpha(0xEA * dim) - card.fillAlpha()) * pressAmount);
        Shapes.roundedBox(extractor, x, y, width, height, card.radius(),
                (faceAlpha << 24) | faceRgbMix, card.borderArgb(), card.borderWidth());

        int fg = idleTextColor;
        if (subLabel != null) {
            int subRgb = mixRgb(idleTextColor & 0xFFFFFF, 0x94A3B8, 0.35f);
            int subFg = (idleTextColor & 0xFF000000) | subRgb;
            drawKeyCaption(extractor, client, label, subLabel, x + width / 2.0f, y + height / 2.0f,
                    fg, subFg, shadow, textScale, height);
        } else {
            drawCenteredText(extractor, client, label, x + width / 2.0f, y + height / 2.0f,
                    fg, shadow, textScale);
        }
    }

    private static void keycapSpace(
            GuiGraphicsExtractor extractor,
            float x,
            float y,
            float width,
            float height,
            float pressAmount,
            int pressRgb,
            int idleTextColor,
            CardStyle card,
            float dim
    ) {
        int faceRgbMix = mixRgb(card.fillRgb(), pressRgb, pressAmount);
        int faceAlpha = Math.round(card.fillAlpha() + (clampAlpha(0xEA * dim) - card.fillAlpha()) * pressAmount);
        Shapes.roundedBox(extractor, x, y, width, height, card.radius(),
                (faceAlpha << 24) | faceRgbMix, card.borderArgb(), card.borderWidth());

        float barW = Math.max(8.0f, width * 0.46f);
        float barH = Math.max(1.5f, height * 0.16f);
        int barRgb = idleTextColor & 0xFFFFFF;
        int barColor = (clampAlpha(0xCC * dim) << 24) | barRgb;
        Shapes.roundedBox(extractor, x + (width - barW) * 0.5f, y + (height - barH) * 0.5f,
                barW, barH, barH * 0.5f, barColor, 0, 0);
    }

    private static void drawKeyCaption(
            GuiGraphicsExtractor extractor,
            Minecraft client,
            String label,
            String subLabel,
            float cx,
            float cy,
            int color,
            int subColor,
            boolean shadow,
            float textScale,
            float keyHeight
    ) {
        float topScale = Math.min(textScale * 0.88f, keyHeight / 17.0f);
        float subScale = Math.min(textScale * 0.66f, keyHeight / 22.0f);
        if (topScale <= 0.05f) {
            return;
        }
        drawCenteredText(extractor, client, label, cx, cy - 3.6f * topScale, color, shadow, topScale);
        drawCenteredText(extractor, client, subLabel, cx, cy + 4.4f * topScale, subColor, shadow, subScale);
    }

    private static void drawCenteredText(
            GuiGraphicsExtractor extractor,
            Minecraft client,
            String text,
            float cx,
            float cy,
            int color,
            boolean shadow,
            float textScale
    ) {
        int labelWidth = client.font.width(text);
        extractor.pose().pushMatrix();
        extractor.pose().translate(cx, cy);
        if (Math.abs(textScale - 1.0f) > 0.001f) {
            extractor.pose().scale(textScale, textScale);
        }
        extractor.text(client.font, text, -labelWidth / 2, -3, color, shadow);
        extractor.pose().popMatrix();
    }

    private static int mixRgb(int a, int b, float t) {
        float k = Math.max(0.0f, Math.min(1.0f, t));
        int ar = (a >> 16) & 0xFF;
        int ag = (a >> 8) & 0xFF;
        int ab = a & 0xFF;
        int br = (b >> 16) & 0xFF;
        int bg = (b >> 8) & 0xFF;
        int bb = b & 0xFF;
        int r = Math.round(ar + (br - ar) * k);
        int g = Math.round(ag + (bg - ag) * k);
        int bl = Math.round(ab + (bb - ab) * k);
        return (r << 16) | (g << 8) | bl;
    }

    private static int mixArgb(int a, int b, float t) {
        float k = Math.max(0.0f, Math.min(1.0f, t));
        int aa = (a >>> 24) & 0xFF;
        int ba = (b >>> 24) & 0xFF;
        int alpha = Math.round(aa + (ba - aa) * k);
        return (alpha << 24) | mixRgb(a & 0xFFFFFF, b & 0xFFFFFF, k);
    }

    public static void drawCrosshair(
            GuiGraphicsExtractor extractor,
            int cx,
            int cy,
            ClientConfig.PvpConfig pvp,
            float zoom
    ) {
        if (pvp == null) {
            return;
        }
        int grid = ClientConfig.normalizeGrid(pvp.crosshairGrid);
        List<String> pattern = ClientConfig.normalizePattern(pvp.crosshairPattern, grid);
        float cell = ClientConfig.clampPixelSize(pvp.crosshairPixelSize) * Math.max(0.01f, zoom);
        float total = grid * cell;
        float originX = cx - total / 2.0f;
        float originY = cy - total / 2.0f;
        boolean invert = pvp.crosshairInvert;
        int color = parseHexRgb(pvp.crosshairColor, 0xFFFFFF) | 0xFF000000;
        extractor.pose().pushMatrix();
        extractor.pose().translate(originX, originY);
        extractor.pose().scale(cell, cell);
        for (int r = 0; r < grid; r++) {
            String row = pattern.get(r);
            for (int c = 0; c < grid; c++) {
                if (row.charAt(c) != '#') {
                    continue;
                }
                if (invert) {
                    // Same blend pipeline vanilla uses to invert the text behind a selection:
                    // every filled cell inverts whatever was drawn under it (world, HUD, menu).
                    extractor.fill(GuiPipeline.INVERT, c, r, c + 1, r + 1, 0xFFFFFFFF);
                } else {
                    extractor.fill(c, r, c + 1, r + 1, color);
                }
            }
        }
        extractor.pose().popMatrix();
    }

    /**
     * Latency for the Ping and Server Stats widgets: the round trip measured by the Server List
     * Ping query when a status has been received (the server's real answer), falling back to the
     * local player's tab-list entry while the first query is in flight or on singleplayer.
     */
    private static int serverPingMs(Minecraft client, LocalPlayer player) {
        int ping = ServerPing.pingMs();
        if (ping >= 0) {
            return ping;
        }
        if (client.getConnection() == null) {
            return 0;
        }
        var info = client.getConnection().getPlayerInfo(player.getUUID());
        return info != null ? info.getLatency() : 0;
    }

    private static List<HudRow> formatModuleRows(
            String id,
            Minecraft client,
            ClientConfig config,
            ClientConfig.HudWidget widget,
            boolean preview
    ) {
        LocalPlayer player = client.player;
        if (player == null) {
            return null;
        }
        boolean label = widget == null || widget.labelOn();
        List<HudRow> rows = new ArrayList<>();
        switch (id) {
            case "fpsCounter" -> rows.add(HudRow.plain(label ? "FPS: " + client.getFps() : String.valueOf(client.getFps())));
            case "cpsCounter" -> {
                String cps = AetherisClientMod.getLeftCps() + " | " + AetherisClientMod.getRightCps();
                rows.add(HudRow.plain(label ? "CPS: " + cps : cps));
            }
            case "coordinates" -> {
                String fmt = widget != null && widget.decimalsOn() ? "%.2f" : "%.0f";
                if (widget == null || widget.multiLineCoordsOn()) {
                    String xStr = String.format(Locale.ROOT, fmt, player.getX());
                    String yStr = String.format(Locale.ROOT, fmt, player.getY());
                    String zStr = String.format(Locale.ROOT, fmt, player.getZ());
                    rows.add(HudRow.plain((label ? "X: " : "") + xStr));
                    if (widget == null || widget.axisOn()) {
                        rows.add(HudRow.split((label ? "Y: " : "") + yStr, shortCompass(player.getYRot())));
                    } else {
                        rows.add(HudRow.plain((label ? "Y: " : "") + yStr));
                    }
                    rows.add(HudRow.plain((label ? "Z: " : "") + zStr));
                } else {
                    String xyz = String.format(Locale.ROOT, fmt + " / " + fmt + " / " + fmt,
                            player.getX(), player.getY(), player.getZ());
                    rows.add(HudRow.plain(label ? "XYZ: " + xyz : xyz));
                }
            }
            case "pingDisplay" -> {
                int ping = serverPingMs(client, player);
                rows.add(HudRow.plain(label ? "Ping: " + ping + " ms" : ping + " ms"));
            }
            case "serverInfo" -> {
                boolean showAddress = widget == null || widget.showAddress();
                boolean showPing = widget == null || widget.showPing();
                boolean showPlayers = widget == null || widget.showPlayers();
                if (showAddress) {
                    String address;
                    if (client.hasSingleplayerServer()) {
                        address = "Singleplayer";
                    } else {
                        ServerData server = client.getCurrentServer();
                        address = (server != null && server.ip != null && !server.ip.isBlank())
                                ? server.ip : "Multiplayer";
                    }
                    rows.add(HudRow.plain("Server: " + address));
                }
                if (showPing) {
                    rows.add(HudRow.plain("Ping: " + serverPingMs(client, player) + " ms"));
                }
                if (showPlayers) {
                    // Prefer the population the server reports in its status response; the tab
                    // list only holds the players this server chose to send to the client.
                    int online = ServerPing.playersOnline();
                    int count = online >= 0 ? online
                            : client.getConnection() == null
                                    ? 1 : client.getConnection().getOnlinePlayers().size();
                    rows.add(HudRow.plain("Players: " + count));
                }
                if (rows.isEmpty() && preview) {
                    rows.add(HudRow.plain("Server Stats"));
                }
            }
            case "armorStatus" -> {
                boolean durability = widget == null || widget.durabilityOn();
                boolean percent = widget == null || widget.percentOn();
                boolean icons = widget == null || widget.itemIconOn();
                boolean any = false;
                for (EquipmentSlot slot : ARMOR_SLOTS) {
                    ItemStack stack = player.getItemBySlot(slot);
                    if (stack.isEmpty()) {
                        continue;
                    }
                    any = true;
                    int color = -1;
                    String text = icons ? "" : stack.getHoverName().getString();
                    if (durability && stack.isDamageableItem()) {
                        int max = stack.getMaxDamage();
                        int left = max - stack.getDamageValue();
                        int pct = max > 0 ? Math.round(left * 100.0f / max) : 100;
                        color = durabilityColor(pct);
                        String durText = percent ? (pct + "%") : (left + "/" + max);
                        if (!icons) {
                            text += " " + left + "/" + max + (percent ? " (" + pct + "%)" : "");
                        } else {
                            text = durText;
                        }
                    } else if (icons) {
                        text = stack.getHoverName().getString();
                    }
                    rows.add(icons ? HudRow.withItem(stack, text, color) : HudRow.colored(text, color));
                }
                if (!any) {
                    rows.add(HudRow.plain(preview ? "Armor Status" : "No armor"));
                }
            }
            case "potionEffects" -> {
                if (player.getActiveEffects().isEmpty()) {
                    rows.add(HudRow.plain(preview ? "Speed II (1:52)" : "No effects"));
                } else {
                    boolean timers = widget == null || widget.timersOn();
                    boolean icons = widget == null || widget.effectIconOn();
                    for (MobEffectInstance effect : player.getActiveEffects()) {
                        String raw = effect.getDescriptionId();
                        String name = capitalize(raw.substring(raw.lastIndexOf('.') + 1).replace('_', ' '));
                        int amp = effect.getAmplifier() + 1;
                        String title = amp > 1 ? name + " " + romanNumeral(amp) : name;
                        int duration = effect.getDuration();
                        String timer = null;
                        if (timers && duration > 0) {
                            int seconds = duration / 20;
                            timer = String.format(Locale.ROOT, "%d:%02d", seconds / 60, seconds % 60);
                        }
                        int effColor = effect.getEffect().value().getColor() & 0xFFFFFF;
                        int brightColor = mixRgb(effColor, 0xFFFFFF, 0.25f);
                        if (icons) {
                            Identifier sprite = Hud.getMobEffectSprite(effect.getEffect());
                            rows.add(HudRow.withEffect(sprite, title, timer, brightColor));
                        } else {
                            rows.add(HudRow.colored(timer != null ? title + " (" + timer + ")" : title, brightColor));
                        }
                    }
                }
            }
            case "comboCounter" -> {
                int combo = AetherisClientMod.getCombo();
                rows.add(HudRow.plain(label ? "Combo: " + combo : String.valueOf(combo)));
            }
            case "reachDisplay" -> {
                boolean hit = AetherisClientMod.getReachDistance() > 0.0;
                String reach = hit ? String.format(Locale.ROOT, "%.2f", AetherisClientMod.getReachDistance()) : "-";
                rows.add(HudRow.plain(label ? "Reach: " + reach + (hit ? " b" : "") : reach));
            }
            case "timeWeather" -> {
                boolean hasLevel = client.level != null;
                if (hasLevel || preview) {
                    long clock = hasLevel ? client.level.getDefaultClockTime() : 0L;
                    long ticks = clock % 24000L;
                    long hours = ((ticks / 1000L) + 6L) % 24L;
                    long minutes = (ticks % 1000L) * 60L / 1000L;
                    String weather = !hasLevel ? "Clear"
                            : client.level.isThundering() ? "Thunder"
                            : client.level.isRaining() ? "Rain" : "Clear";
                    String time = formatHourMinute((int) hours, (int) minutes,
                            widget == null || widget.time24hOn());
                    rows.add(HudRow.plain(label ? "Day " + (clock / 24000L) + ": " + time + " · " + weather : time));
                }
            }
            case "itemInfo" -> {
                ItemStack held = player.getMainHandItem();
                boolean icons = widget == null || widget.itemIconOn();
                if (held.isEmpty()) {
                    rows.add(HudRow.plain("Empty hand"));
                } else {
                    String text = held.getHoverName().getString();
                    if (widget == null || widget.countOn()) {
                        text += " x" + held.getCount();
                    }
                    int color = -1;
                    if (held.isDamageableItem() && (widget == null || widget.durabilityOn())) {
                        int max = held.getMaxDamage();
                        int left = max - held.getDamageValue();
                        int pct = max > 0 ? Math.round(left * 100.0f / max) : 100;
                        color = durabilityColor(pct);
                        text += " (" + left + "/" + max;
                        if (max > 0 && (widget == null || widget.percentOn())) {
                            text += " · " + pct + "%";
                        }
                        text += ")";
                    }
                    rows.add(icons ? HudRow.withItem(held, text, color) : HudRow.colored(text, color));
                }
            }
            case "waypoints" -> {
                boolean hasWaypoints = config.survival.waypointsEnabled && !config.survival.waypoints.isEmpty();
                if (!hasWaypoints) {
                    if (preview) {
                        rows.add(HudRow.plain("Waypoints: none"));
                    } else {
                        return null;
                    }
                } else {
                    boolean coords = widget == null || widget.coordinatesOn();
                    boolean distance = widget == null || widget.distanceOn();
                    for (ClientConfig.Waypoint wp : config.survival.waypoints) {
                        if (wp == null) {
                            continue;
                        }
                        StringBuilder sb = new StringBuilder(wp.name == null ? "Waypoint" : wp.name);
                        if (coords) {
                            sb.append(String.format(Locale.ROOT, ": %.0f, %.0f, %.0f", wp.x, wp.y, wp.z));
                        }
                        if (distance) {
                            double dx = wp.x - player.getX();
                            double dy = wp.y - player.getY();
                            double dz = wp.z - player.getZ();
                            sb.append(String.format(Locale.ROOT, " (%.0fm)", Math.sqrt(dx * dx + dy * dy + dz * dz)));
                        }
                        rows.add(HudRow.plain(sb.toString()));
                    }
                }
            }
            case "clock" -> {
                String time = formatClock(LocalTime.now(),
                        widget == null || widget.clockSecondsOn(),
                        widget == null || widget.clock24hOn());
                rows.add(HudRow.plain(label ? "Clock: " + time : time));
                if (widget == null || widget.dateOn()) {
                    rows.add(HudRow.colored(LocalDate.now().format(DATE_FMT), 0xCBD5E1));
                }
            }
            case "memory" -> {
                Runtime runtime = Runtime.getRuntime();
                long maxMb = runtime.maxMemory() / (1024L * 1024L);
                long usedMb = (runtime.totalMemory() - runtime.freeMemory()) / (1024L * 1024L);
                int percent = maxMb <= 0L ? 0 : (int) Math.round(usedMb * 100.0 / maxMb);
                String text = usedMb + " / " + maxMb + " MB";
                if (label) {
                    text = "Mem: " + text;
                }
                if (widget == null || widget.percentOn()) {
                    text += " (" + percent + "%)";
                }
                rows.add(HudRow.plain(text));
            }
            case "sessionTime" -> {
                long seconds = AetherisClientMod.getSessionSeconds();
                String text = String.format(Locale.ROOT, "%d:%02d:%02d",
                        seconds / 3600L, (seconds % 3600L) / 60L, seconds % 60L);
                rows.add(HudRow.plain(label ? "Session: " + text : text));
            }
            case "direction" -> {
                Direction facing = player.getDirection();
                StringBuilder sb = new StringBuilder();
                if (label) {
                    sb.append("Facing: ");
                }
                sb.append(capitalize(facing.getName()));
                if (widget != null && widget.axisOn()) {
                    sb.append(" (").append(axisHint(facing)).append(")");
                }
                if (widget != null && widget.yawOn()) {
                    sb.append(String.format(Locale.ROOT, " · %.0f°", player.getYRot()));
                }
                rows.add(HudRow.plain(sb.toString()));
            }
            case "biome" -> {
                if (client.level != null) {
                    BlockPos pos = player.blockPosition();
                    String raw = client.level.getBiome(pos).getRegisteredName();
                    String name = capitalize(raw.substring(raw.lastIndexOf(':') + 1).replace('_', ' '));
                    rows.add(HudRow.plain(label ? "Biome: " + name : name));
                } else if (preview) {
                    rows.add(HudRow.plain(label ? "Biome: Plains" : "Plains"));
                }
            }
            case "saturation" -> {
                float saturation = player.getFoodData().getSaturationLevel();
                int food = player.getFoodData().getFoodLevel();
                String text = String.format(Locale.ROOT, label ? "Sat: %.1f | Food: %d" : "%.1f | %d", saturation, food);
                if (widget == null || widget.percentOn()) {
                    text += " (" + Math.round(Math.max(0, Math.min(20, food)) * 5.0f) + "%)";
                }
                rows.add(HudRow.plain(text));
            }
            case "minimap" -> {
                if (preview) {
                    rows.add(HudRow.plain("Minimap (planned)"));
                } else {
                    return null;
                }
            }
            default -> {
                return null;
            }
        }
        return rows;
    }

    private static int durabilityColor(int percent) {
        if (percent >= 65) return 0x4ADE80;
        if (percent >= 35) return 0xFBBF4C;
        return 0xFF6B7D;
    }

    private static String shortCompass(float yaw) {
        double norm = ((yaw % 360.0) + 360.0) % 360.0;
        String[] dirs = {"S", "SW", "W", "NW", "N", "NE", "E", "SE"};
        int idx = (int) Math.round(norm / 45.0) % 8;
        return dirs[idx];
    }

    private static String romanNumeral(int n) {
        return switch (n) {
            case 1 -> "I";
            case 2 -> "II";
            case 3 -> "III";
            case 4 -> "IV";
            case 5 -> "V";
            default -> String.valueOf(n);
        };
    }

    private static String axisHint(Direction facing) {
        int sx = facing.getStepX();
        if (sx != 0) {
            return sx > 0 ? "+X" : "-X";
        }
        int sz = facing.getStepZ();
        return sz > 0 ? "+Z" : "-Z";
    }

    private static String formatHourMinute(int hour, int minute, boolean h24) {
        if (h24) {
            return String.format(Locale.ROOT, "%02d:%02d", hour, minute);
        }
        String suffix = hour < 12 ? "AM" : "PM";
        int h12 = hour % 12 == 0 ? 12 : hour % 12;
        return String.format(Locale.ROOT, "%d:%02d %s", h12, minute, suffix);
    }

    private static String formatClock(LocalTime now, boolean seconds, boolean h24) {
        int hour = now.getHour();
        int minute = now.getMinute();
        if (h24) {
            return seconds
                    ? String.format(Locale.ROOT, "%02d:%02d:%02d", hour, minute, now.getSecond())
                    : String.format(Locale.ROOT, "%02d:%02d", hour, minute);
        }
        String suffix = hour < 12 ? "AM" : "PM";
        int h12 = hour % 12 == 0 ? 12 : hour % 12;
        return seconds
                ? String.format(Locale.ROOT, "%d:%02d:%02d %s", h12, minute, now.getSecond(), suffix)
                : String.format(Locale.ROOT, "%d:%02d %s", h12, minute, suffix);
    }

    private static String capitalize(String s) {
        if (s == null || s.isEmpty()) return "";
        return Character.toUpperCase(s.charAt(0)) + s.substring(1);
    }

    private static int parseHexRgb(String hex, int fallback) {
        try {
            String clean = hex.startsWith("#") ? hex.substring(1) : hex;
            return Integer.parseInt(clean, 16) & 0xFFFFFF;
        } catch (NumberFormatException | NullPointerException ignored) {
            return fallback;
        }
    }
}
