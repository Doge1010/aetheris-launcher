package dev.aetheris.client.hud;

import dev.aetheris.client.AetherisClientMod;
import dev.aetheris.client.config.ClientConfig;
import dev.aetheris.client.gui.HudEditorScreen;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.world.scores.DisplaySlot;
import net.minecraft.world.scores.Objective;
import net.minecraft.world.scores.PlayerScoreEntry;
import net.minecraft.world.scores.Scoreboard;
import org.joml.Matrix3x2fStack;

import java.util.Collection;

/**
 * Shared layout math for the vanilla (and server-drawn) HUD elements that the Aetheris mixins
 * wrap: hotbar, health, hunger, armor, air bubbles, selected item name, action bar, title, boss
 * bar, potion icons, scoreboard, chat, tab list and sound subtitles.
 *
 * <p>Each element keeps vanilla's own layout. Aetheris only applies a user offset and a scale
 * around the element's natural pivot (for example the bottom-centre of the hotbar or the right
 * edge of the scoreboard, so scaling grows inward from the screen edge), plus an optional hide.
 * The same default boxes are used by the HUD layout editor for its draggable outlines, so what
 * the editor shows is exactly where the Mixins put the vanilla content.</p>
 */
public final class VanillaHud {
    private VanillaHud() {}

    /**
     * Vanilla's default box for an element at the current GUI size, in GUI pixels:
     * {@code {x, y, width, height}}. These are the "offset 0, scale 1" bounds.
     */
    public static int[] defaultBox(int w, int h, String id) {
        return switch (id) {
            case "hotbar" -> new int[]{(w - 182) / 2, h - 22, 182, 22};
            case "health" -> new int[]{w / 2 - 91, h - 39, 81, 9};
            case "armor" -> new int[]{w / 2 - 91, h - 49, 81, 9};
            case "hunger" -> new int[]{w / 2 + 10, h - 39, 81, 9};
            case "air" -> new int[]{w / 2 + 10, h - 49, 81, 9};
            case "selectedItem" -> new int[]{w / 2 - 80, h - 60, 160, 11};
            case "actionBar" -> new int[]{w / 2 - 100, h - 72, 200, 12};
            case "title" -> new int[]{w / 2 - 160, h / 2 - 40, 320, 62};
            case "bossBar" -> new int[]{w / 2 - 91, 12, 182, 19};
            case "effects" -> new int[]{w - 201, 1, 200, 25};
            case "scoreboard" -> scoreboardBox(w, h);
            case "chat" -> new int[]{0, h - 180, 320, 140};
            case "tabList" -> new int[]{w / 2 - 150, 10, 300, 100};
            case "subtitles" -> new int[]{w / 2 - 300, h - 95, 300, 60};
            default -> new int[]{w / 2 - 80, h / 2 - 20, 160, 40};
        };
    }

    /** The point an element scales around: {@code {x, y}} in GUI pixels. */
    public static float[] pivot(int[] box, String id) {
        float x = box[0];
        float y = box[1];
        float w = box[2];
        float h = box[3];
        return switch (id) {
            // Right-anchored: scale grows leftwards / downwards from the right edge.
            case "scoreboard" -> new float[]{x + w, y + h / 2.0f};
            case "effects", "subtitles" -> new float[]{x + w, id.equals("effects") ? y : y + h};
            // Bottom-left anchored: chat grows right and up from the bottom-left corner.
            case "chat" -> new float[]{x, y + h};
            // Centred: title / subtitle.
            case "title" -> new float[]{x + w / 2.0f, y + h / 2.0f};
            // Top-centre anchored: boss bar and tab list grow downwards.
            case "bossBar", "tabList" -> new float[]{x + w / 2.0f, y};
            // Bottom-centre anchored: the hotbar row and everything sitting on it.
            case "hotbar", "health", "hunger", "armor", "air", "selectedItem", "actionBar" ->
                    new float[]{x + w / 2.0f, y + h};
            default -> new float[]{x, y};
        };
    }

    /** Vanilla sidebar size estimated from the scoreboard that is currently displayed. */
    private static int[] scoreboardBox(int w, int h) {
        try {
            Minecraft client = Minecraft.getInstance();
            if (client != null && client.level != null) {
                Scoreboard scoreboard = client.level.getScoreboard();
                Objective objective = scoreboard.getDisplayObjective(DisplaySlot.SIDEBAR);
                if (objective != null) {
                    Font font = client.font;
                    int textWidth = font.width(objective.getDisplayName());
                    int lines = 0;
                    Collection<PlayerScoreEntry> entries = scoreboard.listPlayerScores(objective);
                    for (PlayerScoreEntry entry : entries) {
                        if (entry == null || entry.isHidden()) {
                            continue;
                        }
                        lines++;
                        textWidth = Math.max(textWidth, font.width(entry.ownerName()) + 4);
                    }
                    lines = Math.max(1, Math.min(15, lines));
                    int boxW = Math.max(44, Math.min(w - 8, textWidth + 10));
                    int boxH = lines * 9 + 11;
                    return new int[]{w - boxW - 4, Math.max(0, h / 2 - boxH / 2 - 2), boxW, boxH};
                }
            }
        } catch (RuntimeException ignored) {
            // Fall through to the neutral placeholder box.
        }
        return new int[]{w - 130, h / 2 - 40, 126, 70};
    }

    /**
     * On-screen bounds of a vanilla element for the given settings: {@code {x, y, w, h}}.
     * The box is the default box scaled around the element's pivot and shifted by the offset.
     */
    public static int[] bounds(int guiW, int guiH, String id, ClientConfig.VanillaElement el) {
        int[] box = defaultBox(guiW, guiH, id);
        if (el == null) {
            return box;
        }
        float s = scaleOf(el);
        float[] pv = pivot(box, id);
        float x = pv[0] + el.offsetX + (box[0] - pv[0]) * s;
        float y = pv[1] + el.offsetY + (box[1] - pv[1]) * s;
        return new int[]{
                Math.round(x),
                Math.round(y),
                Math.max(1, Math.round(box[2] * s)),
                Math.max(1, Math.round(box[3] * s))
        };
    }

    /** Scale clamped to the range the editor and config accept. */
    public static float scaleOf(ClientConfig.VanillaElement el) {
        if (el == null || !Float.isFinite(el.scale) || el.scale <= 0.0f) {
            return 1.0f;
        }
        return Math.max(ClientConfig.ELEMENT_MIN_SCALE, Math.min(ClientConfig.ELEMENT_MAX_SCALE, el.scale));
    }

    private static boolean transformed(ClientConfig.VanillaElement el) {
        return Math.abs(el.offsetX) > 0.001f || Math.abs(el.offsetY) > 0.001f
                || Math.abs(scaleOf(el) - 1.0f) > 0.001f;
    }

    /**
     * Called at the HEAD of a vanilla element's render method. Pushes and transforms the pose
     * around the element's pivot when the user moved or scaled it.
     *
     * @return true when the element is hidden and the caller should cancel vanilla rendering
     */
    public static boolean begin(GuiGraphicsExtractor extractor, String id) {
        if (HudEditorScreen.vanillaEditorOpen()) {
            // The vanilla layout editor draws its own realistic previews of every element
            // (see VanillaPreview), so the live vanilla HUD is cancelled while it is open.
            return true;
        }
        ClientConfig config = AetherisClientMod.getConfig();
        if (config == null || !config.enabled) {
            return false;
        }
        ClientConfig.VanillaElement el = config.elementFor(id);
        if (el == null) {
            return false;
        }
        if (el.hidden) {
            return true;
        }
        if (!transformed(el)) {
            return false;
        }
        int[] box = defaultBox(extractor.guiWidth(), extractor.guiHeight(), id);
        float[] pv = pivot(box, id);
        float scale = scaleOf(el);
        Matrix3x2fStack pose = extractor.pose();
        pose.pushMatrix();
        // Move the pivot by the offset, scale around it, and translate back.
        pose.translate(el.offsetX + pv[0], el.offsetY + pv[1]);
        pose.scale(scale, scale);
        pose.translate(-pv[0], -pv[1]);
        return false;
    }

    /** Called at the RETURN of a vanilla element's render method (pairs with {@link #begin}). */
    public static void end(GuiGraphicsExtractor extractor, String id) {
        if (HudEditorScreen.vanillaEditorOpen()) {
            // Paired with the cancelled begin(): nothing was pushed, so never pop here.
            return;
        }
        ClientConfig config = AetherisClientMod.getConfig();
        if (config == null || !config.enabled) {
            return;
        }
        ClientConfig.VanillaElement el = config.elementFor(id);
        if (el == null || el.hidden || !transformed(el)) {
            return;
        }
        extractor.pose().popMatrix();
    }
}
