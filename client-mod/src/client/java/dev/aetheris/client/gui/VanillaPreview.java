package dev.aetheris.client.gui;

import dev.aetheris.client.hud.VanillaHud;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.GuiPipeline;
import net.minecraft.resources.Identifier;

/**
 * Realistic previews for the vanilla HUD editor. Instead of empty placeholder boxes, each
 * vanilla element is drawn with the game's own HUD sprites ({@code hud/hotbar},
 * {@code hud/heart/full}, {@code hud/armor_full}, {@code hud/food_full}, {@code hud/air},
 * {@code boss_bar/...}) and representative sample text, laid out in vanilla's default box and
 * scaled exactly like the live element. While this editor mode is open the real vanilla
 * elements are cancelled (see {@link VanillaHud#begin}), so the preview is the only copy on
 * screen and does not ghost behind the real HUD.
 */
final class VanillaPreview {
    private static final Identifier HOTBAR = Identifier.withDefaultNamespace("hud/hotbar");
    private static final Identifier HOTBAR_SELECTION = Identifier.withDefaultNamespace("hud/hotbar_selection");
    private static final Identifier HEART_FULL = Identifier.withDefaultNamespace("hud/heart/full");
    private static final Identifier HEART_HALF = Identifier.withDefaultNamespace("hud/heart/half");
    private static final Identifier HEART_EMPTY = Identifier.withDefaultNamespace("hud/heart/container");
    private static final Identifier ARMOR_FULL = Identifier.withDefaultNamespace("hud/armor_full");
    private static final Identifier ARMOR_HALF = Identifier.withDefaultNamespace("hud/armor_half");
    private static final Identifier ARMOR_EMPTY = Identifier.withDefaultNamespace("hud/armor_empty");
    private static final Identifier FOOD_FULL = Identifier.withDefaultNamespace("hud/food_full");
    private static final Identifier FOOD_HALF = Identifier.withDefaultNamespace("hud/food_half");
    private static final Identifier FOOD_EMPTY = Identifier.withDefaultNamespace("hud/food_empty");
    private static final Identifier AIR = Identifier.withDefaultNamespace("hud/air");
    private static final Identifier AIR_EMPTY = Identifier.withDefaultNamespace("hud/air_empty");
    private static final Identifier EFFECT_BG = Identifier.withDefaultNamespace("hud/effect_background");
    private static final Identifier BOSS_BG = Identifier.withDefaultNamespace("boss_bar/purple_background");
    private static final Identifier BOSS_PROGRESS = Identifier.withDefaultNamespace("boss_bar/purple_progress");

    private static final int WHITE = 0xFFFFFFFF;

    private VanillaPreview() {}

    /**
     * Paints a representative preview of the vanilla element {@code id} inside {@code bounds}
     * (on-screen {@code {x, y, w, h}} in GUI pixels, already offset and scaled).
     */
    static void paint(GuiGraphicsExtractor ex, Font font, int guiW, int guiH, String id, int[] bounds) {
        if (bounds[2] <= 0 || bounds[3] <= 0) {
            return;
        }
        int[] box = VanillaHud.defaultBox(guiW, guiH, id);
        if (box[2] <= 0 || box[3] <= 0) {
            return;
        }
        float s = bounds[2] / (float) box[2];
        ex.pose().pushMatrix();
        // Move and scale the default box onto the element's on-screen bounds, then draw the
        // art in vanilla's own coordinates.
        ex.pose().translate(bounds[0] - box[0] * s, bounds[1] - box[1] * s);
        ex.pose().scale(s, s);
        switch (id) {
            case "hotbar" -> paintHotbar(ex, box);
            case "health" -> paintHealth(ex, box);
            case "armor" -> paintArmor(ex, box);
            case "hunger" -> paintHunger(ex, box);
            case "air" -> paintAir(ex, box);
            case "selectedItem" -> Ui.textShadow(ex, font, "Diamond Sword",
                    box[0] + (box[2] - font.width("Diamond Sword")) / 2, box[1] + 1, WHITE);
            case "actionBar" -> Ui.textShadow(ex, font, "Action bar message",
                    box[0] + (box[2] - font.width("Action bar message")) / 2, box[1] + 2, 0xFFF2F2F2);
            case "title" -> paintTitle(ex, font, box);
            case "bossBar" -> paintBossBar(ex, font, box);
            case "effects" -> paintEffects(ex, font, box);
            case "scoreboard" -> paintScoreboard(ex, font, box);
            case "chat" -> paintChat(ex, font, box);
            case "tabList" -> paintTabList(ex, font, box);
            case "subtitles" -> paintSubtitles(ex, font, box);
            default -> { }
        }
        ex.pose().popMatrix();
    }

    private static void sprite(GuiGraphicsExtractor ex, Identifier sprite, int x, int y, int w, int h) {
        Shapes.nextLayer(ex);
        ex.blitSprite(GuiPipeline.TEXTURED, sprite, x, y, w, h);
    }

    /** Hotbar texture with the selected-slot frame on the fifth slot. */
    private static void paintHotbar(GuiGraphicsExtractor ex, int[] box) {
        sprite(ex, HOTBAR, box[0], box[1], 182, 22);
        sprite(ex, HOTBAR_SELECTION, box[0] + 4 * 20 - 1, box[1] - 1, 24, 24);
    }

    /** Ten hearts: seven full, one half, two empty (container). */
    private static void paintHealth(GuiGraphicsExtractor ex, int[] box) {
        for (int i = 0; i < 10; i++) {
            Identifier heart = i < 7 ? HEART_FULL : (i == 7 ? HEART_HALF : HEART_EMPTY);
            sprite(ex, heart, box[0] + i * 8, box[1], 9, 9);
        }
    }

    /** Ten armor icons: five full, one half, four empty. */
    private static void paintArmor(GuiGraphicsExtractor ex, int[] box) {
        for (int i = 0; i < 10; i++) {
            Identifier icon = i < 5 ? ARMOR_FULL : (i == 5 ? ARMOR_HALF : ARMOR_EMPTY);
            sprite(ex, icon, box[0] + i * 8, box[1], 9, 9);
        }
    }

    /** Ten hunger icons, right-aligned like vanilla: seven full, one half, two empty. */
    private static void paintHunger(GuiGraphicsExtractor ex, int[] box) {
        for (int i = 0; i < 10; i++) {
            Identifier icon = i < 7 ? FOOD_FULL : (i == 7 ? FOOD_HALF : FOOD_EMPTY);
            sprite(ex, icon, box[0] + box[2] - 9 - i * 8, box[1], 9, 9);
        }
    }

    /** Ten air bubbles, right-aligned: six full, four popped/empty. */
    private static void paintAir(GuiGraphicsExtractor ex, int[] box) {
        for (int i = 0; i < 10; i++) {
            Identifier icon = i < 6 ? AIR : AIR_EMPTY;
            sprite(ex, icon, box[0] + box[2] - 9 - i * 8, box[1], 9, 9);
        }
    }

    /** Big title over a smaller yellow subtitle, both posed-scaled like vanilla's title text. */
    private static void paintTitle(GuiGraphicsExtractor ex, Font font, int[] box) {
        int cx = box[0] + box[2] / 2;
        textScaled(ex, font, "Title", cx, box[1] + 5, 3.0f, 0xFFFFFFFF);
        textScaled(ex, font, "Subtitle", cx, box[1] + 36, 2.0f, 0xFFFFFF55);
    }

    private static void textScaled(GuiGraphicsExtractor ex, Font font, String text, int cx, int y, float scale, int color) {
        int w = font.width(text);
        Shapes.nextLayer(ex);
        ex.pose().pushMatrix();
        ex.pose().translate(cx, y);
        ex.pose().scale(scale, scale);
        ex.text(font, text, -w / 2, 0, color, true);
        ex.pose().popMatrix();
    }

    /** Boss name centred over the purple boss-bar texture filled to about 72%. */
    private static void paintBossBar(GuiGraphicsExtractor ex, Font font, int[] box) {
        String name = "Wither";
        Ui.textShadow(ex, font, name, box[0] + (box[2] - font.width(name)) / 2, box[1] + 1, WHITE);
        int barY = box[1] + 11;
        int barH = 5;
        sprite(ex, BOSS_BG, box[0], barY, box[2], barH);
        sprite(ex, BOSS_PROGRESS, box[0], barY, Math.max(1, Math.round(box[2] * 0.72f)), barH);
    }

    /** Two potion-effect icons in the top-right corner (plus their timers to the left). */
    private static void paintEffects(GuiGraphicsExtractor ex, Font font, int[] box) {
        int icon = 24;
        for (int i = 0; i < 2; i++) {
            int ix = box[0] + box[2] - icon - i * icon;
            sprite(ex, EFFECT_BG, ix, box[1], icon, icon);
            // Coloured placeholder icon inside the real effect frame (speed blue, strength red).
            Ui.roundedFrame(ex, ix + 3, box[1] + 3, icon - 6, icon - 6, 5,
                    i == 0 ? 0xFF4C8DFF : 0xFFE05B5B, 0xFF1B2233, 1);
            Ui.roundedFrame(ex, ix + 7, box[1] + 7, icon - 14, icon - 14, 3, 0x66FFFFFF, 0, 0);
            String timer = i == 0 ? "1:20" : "0:35";
            Ui.text(ex, font, timer, ix - 3 - font.width(timer), box[1] + 8, WHITE);
        }
    }

    /** Sidebar scoreboard: dark panel, amber title, player names and red score numbers. */
    private static void paintScoreboard(GuiGraphicsExtractor ex, Font font, int[] box) {
        Ui.roundedFrame(ex, box[0], box[1], box[2], box[3], 3, 0x8C000000, 0x33FFFFFF, 1);
        String title = "Aetheris";
        Ui.text(ex, font, title, box[0] + (box[2] - font.width(title)) / 2, box[1] + 4, 0xFFFFAA00);
        String[] names = {"Steve", "Alex", "Kai", "Mira"};
        for (int i = 0; i < names.length; i++) {
            int ly = box[1] + 15 + i * 9;
            if (ly + 9 > box[1] + box[3]) {
                break;
            }
            Ui.text(ex, font, names[i], box[0] + 4, ly, WHITE);
            String score = String.valueOf(14 - i);
            Ui.text(ex, font, score, box[0] + box[2] - 4 - font.width(score), ly, 0xFFFF5555);
        }
    }

    /** Chat lines anchored to the bottom-left of the chat box, each on its own dark strip. */
    private static void paintChat(GuiGraphicsExtractor ex, Font font, int[] box) {
        String[] lines = {
                "<Steve> anyone need diamonds?",
                "<Alex> omw to the village",
                "<Steve> bringing a map"
        };
        int shown = Math.min(lines.length, Math.max(1, box[3] / 9));
        for (int i = 0; i < shown; i++) {
            String line = lines[lines.length - shown + i];
            int ly = box[1] + box[3] - (shown - i) * 9;
            Ui.fill(ex, box[0], ly, box[0] + font.width(line) + 8, ly + 9, 0x80000000);
            Ui.text(ex, font, line, box[0] + 4, ly, WHITE);
        }
    }

    /** Tab list: translucent panel, amber header and two columns of player names. */
    private static void paintTabList(GuiGraphicsExtractor ex, Font font, int[] box) {
        Ui.roundedFrame(ex, box[0], box[1], box[2], box[3], 3, 0x66000000, 0x33FFFFFF, 1);
        String header = "Aetheris SMP";
        Ui.text(ex, font, header, box[0] + (box[2] - font.width(header)) / 2, box[1] + 4, 0xFFFFAA00);
        String[] players = {"Steve", "Alex", "Kai", "Mira", "Nova", "Rin"};
        int colW = (box[2] - 8) / 2;
        for (int i = 0; i < players.length; i++) {
            int col = i / 5;
            int row = i % 5;
            int px = box[0] + 4 + col * colW;
            int py = box[1] + 16 + row * 9;
            if (py + 9 > box[1] + box[3]) {
                break;
            }
            Ui.text(ex, font, players[i], px, py, WHITE);
        }
    }

    /** Sound subtitle lines bottom-anchored in a translucent box with direction arrows. */
    private static void paintSubtitles(GuiGraphicsExtractor ex, Font font, int[] box) {
        Ui.roundedFrame(ex, box[0], box[1], box[2], box[3], 3, 0x80000000, 0x33FFFFFF, 1);
        String[] sounds = {"Footsteps", "Cave sounds", "Rain"};
        String[] arrows = {">", "<", ">"};
        for (int i = 0; i < sounds.length; i++) {
            int ly = box[1] + box[3] - (sounds.length - i) * 9;
            Ui.text(ex, font, sounds[i], box[0] + 4, ly, WHITE);
            Ui.text(ex, font, arrows[i], box[0] + box[2] - 4 - font.width(arrows[i]), ly, 0xFFB0B0B0);
        }
    }
}
