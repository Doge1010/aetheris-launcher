package dev.aetheris.client.gui;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.GuiPipeline;
import net.minecraft.resources.Identifier;

/**
 * Smooth vector icons for the mod cards in the in-game menu (Mods tab) and the brand mark in the
 * menu header.
 *
 * <p>Every glyph is rendered with signed-distance fields into
 * {@code assets/aetheris-client/textures/gui/icons.png}, a 384x64 atlas of 32x32 cells (21
 * widget icons plus a full cell each for the star and the logo) shipped with a matching
 * {@code .mcmeta} ({@code blur: true, clamp: true}). The atlas is high-resolution and
 * anti-aliased, and it is sampled with linear filtering, so sprite edges stay smooth at the
 * sizes the menu draws them (a 32 px cell becomes a 10 px card icon, an 8 px star or the 16 px
 * header logo). The atlas is white-on-transparent, so the caller's ARGB colour tints it: white
 * on an enabled tile, muted when the mod is off or planned.</p>
 */
public final class HudIcons {
    /** Pseudo-id for the brand mark drawn in the menu header (not a widget icon). */
    public static final String LOGO_ID = "__logo";
    private static final String STAR_ID = "__star";

    private static final Identifier ATLAS =
            Identifier.fromNamespaceAndPath("aetheris-client", "textures/gui/icons.png");
    private static final int ATLAS_W = 384;
    private static final int ATLAS_H = 64;
    /** Side of every atlas cell in texels (drawn at 8-16 GUI pixels by the menu). */
    private static final int CELL = 32;
    private static final int COLUMNS = 12;

    /** Icon ids in atlas order: {@value #COLUMNS} per row, each cell {@value #CELL} pixels wide. */
    private static final String[] ICONS = {
            "keystrokes", "cpsCounter", "fpsCounter", "pingDisplay", "serverInfo", "armorStatus",
            "potionEffects", "comboCounter", "reachDisplay", "coordinates", "waypoints", "minimap",
            "timeWeather", "itemInfo", "clock", "memory", "sessionTime", "direction",
            "biome", "saturation", "blockOutlines"
    };

    // The star and the logo sit in the free space at the right end of the atlas' second row.
    private static final int STAR_U = 288;
    private static final int STAR_V = 32;
    private static final int STAR_SIZE = 32;
    private static final int LOGO_U = 320;
    private static final int LOGO_V = 32;
    private static final int LOGO_SIZE = 32;

    private HudIcons() {}

    /**
     * Draws the icon of HUD widget {@code id} (or {@link #LOGO_ID}) inside a square of
     * {@code size} GUI pixels whose top-left corner is at {@code (x, y)}. {@code color} is ARGB
     * and tints the sprite (alpha is honoured); unknown ids draw nothing.
     */
    public static void draw(GuiGraphicsExtractor ex, String id, float x, float y, float size, int color) {
        if (id == null || !(size > 0.5f) || (color >>> 24) == 0) {
            return;
        }
        int u;
        int v;
        int source;
        if (LOGO_ID.equals(id)) {
            u = LOGO_U;
            v = LOGO_V;
            source = LOGO_SIZE;
        } else if (STAR_ID.equals(id)) {
            u = STAR_U;
            v = STAR_V;
            source = STAR_SIZE;
        } else {
            int index = indexOf(id);
            if (index < 0) {
                return;
            }
            u = (index % COLUMNS) * CELL;
            v = (index / COLUMNS) * CELL;
            source = CELL;
        }
        // Integer destination sizes cover every size the menu uses (10 px card icons, 8 px star,
        // 16 px header logo); linear filtering smooths the 32 px cell down to that size.
        int px = Math.round(x);
        int py = Math.round(y);
        int dest = Math.max(1, Math.round(size));
        ex.blit(GuiPipeline.TEXTURED, ATLAS, px, py, u, v, dest, dest, source, source,
                ATLAS_W, ATLAS_H, color);
    }

    private static int indexOf(String id) {
        for (int i = 0; i < ICONS.length; i++) {
            if (ICONS[i].equals(id)) {
                return i;
            }
        }
        return -1;
    }
}
