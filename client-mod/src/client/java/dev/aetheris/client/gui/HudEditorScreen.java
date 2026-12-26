package dev.aetheris.client.gui;

import com.mojang.blaze3d.platform.InputConstants;
import dev.aetheris.client.config.ClientConfig;
import dev.aetheris.client.hud.HudRenderer;
import dev.aetheris.client.hud.VanillaHud;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.input.KeyEvent;
import net.minecraft.client.input.MouseButtonEvent;
import net.minecraft.network.chat.Component;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/**
 * HUD layout editor. It has two separate modes:
 * <ul>
 *   <li><b>Mods mode</b> ({@code vanillaMode = false}, opened from the corner "Edit HUD"
 *       button): every enabled HUD mod widget is drawn live at its real position and scale
 *       from the draft config; the vanilla HUD keeps rendering underneath so widgets can be
 *       lined up against the real hotbar.</li>
 *   <li><b>Vanilla mode</b> ({@code vanillaMode = true}, opened from the corner "Edit Vanilla" pill):
 *       the real vanilla HUD is cancelled and every shown vanilla element is drawn as a
 *       realistic preview ({@link VanillaPreview}: real hotbar / heart / armor / food / air
 *       and boss-bar textures plus sample text) at its real position and scale.</li>
 * </ul>
 * Only the elements of the editor's own mode are shown, hit-tested and snapped to. Disabled
 * widgets and hidden vanilla elements are not shown here (switch them on in the menu tabs).
 *
 * <ul>
 *   <li>Drag anything with the left mouse button to move it. It gently snaps to the screen
 *       centre and to the screen edges (a small 6 px margin inside the screen, never flush
 *       against it) and to other elements' edges and centres (hold Shift to move freely),
 *       showing a guide line while snapped.</li>
 *   <li>Grab the rounded green resize handle at the bottom-right corner of a hovered element and drag
 *       it to scale it (0.25x - 3.0x, 0.05 steps); the current scale is shown next to the
 *       box. Scrolling over an element resizes it too. Vanilla elements scale around their
 *       natural pivot (bottom-centre for the hotbar, right edge for the scoreboard, top-right
 *       for potion icons, ...).</li>
 *   <li>Right-click a custom widget to turn it off, or a vanilla element to hide it (turn it
 *       back on in the Mods / Vanilla HUD tab).</li>
 *   <li>Done / Esc / Right Shift returns to the Aetheris menu; the menu saves the draft
 *       to {@code config/aetheris-client.json} when it closes.</li>
 * </ul>
 */
public final class HudEditorScreen extends Screen {
    private static final int GRID = 24;
    private static final int TOP_BAR = 25;
    private static final int BOTTOM_BAR = 26;
    /** Gap kept between an element and the screen edges; edge snaps land on this margin. */
    private static final int EDGE_MARGIN = 6;
    private static final float SCALE_STEP = 0.05f;
    private static final float MIN_SCALE = 0.25f;
    private static final float MAX_SCALE = 3.0f;
    private static final int HANDLE_SIZE = 6;
    private static final int HANDLE_HIT = 8;
    private static final float SNAP_DISTANCE = 4.0f;
    private static final int GUIDE_COLOR = 0xFF55D7FF;
    private static final String VANILLA_PREFIX = "vanilla:";

    private final AetherisMenuScreen parent;
    private final ClientConfig config;
    /** True for the vanilla-only editor (realistic previews); false for the HUD mods editor. */
    private final boolean vanillaMode;
    /** Key being dragged/resized. Custom widgets use their id; vanilla elements use "vanilla:id". */
    private String dragKey;
    private String resizeKey;
    private double lastMouseX;
    private double lastMouseY;
    /** Unsnapped drag position (widget x/y or vanilla offsetX/Y). Never fed back from snapping. */
    private float dragRawX;
    private float dragRawY;
    private float resizeAnchorX;
    private float resizeAnchorY;
    private float resizeBaseW;
    private float resizeBaseH;
    private float resizeStartScale;
    /** Vanilla resize geometry: default box and pivot of the element being resized. */
    private int[] resizeBox;
    private float[] resizePivot;
    /** Guide line positions (in GUI pixels) while a drag is snapped, NaN when not snapped. */
    private float guideX = Float.NaN;
    private float guideY = Float.NaN;

    public HudEditorScreen(AetherisMenuScreen parent) {
        this(parent, false);
    }

    public HudEditorScreen(AetherisMenuScreen parent, boolean vanillaMode) {
        super(Component.literal(vanillaMode ? "Aetheris Vanilla HUD Layout" : "Aetheris HUD Layout"));
        this.parent = parent;
        this.config = parent.working;
        this.vanillaMode = vanillaMode;
    }

    /**
     * True while the vanilla-only layout editor is open. The vanilla HUD mixins check this
     * and cancel the live elements, so only the editor's realistic previews are on screen.
     */
    public static boolean vanillaEditorOpen() {
        Minecraft client = Minecraft.getInstance();
        return client != null && client.gui != null
                && client.gui.screen() instanceof HudEditorScreen editor && editor.vanillaMode;
    }

    /** Profile currently being edited: the profile selected in the menu's Profiles tab. */
    private ClientConfig.HudProfile profile() {
        return parent.editingProfile();
    }

    @Override
    public void onClose() {
        // Back to the menu (not out of the menu); the draft lives in the parent screen.
        if (minecraft != null) {
            minecraft.gui.setScreen(parent);
        }
    }

    @Override
    public boolean keyPressed(KeyEvent event) {
        if (event.isEscape() || event.key() == InputConstants.KEY_RSHIFT) {
            onClose();
            return true;
        }
        return super.keyPressed(event);
    }

    // ------------------------------------------------------------------
    // Editor items: custom widgets + vanilla HUD elements
    // ------------------------------------------------------------------

    private static boolean isVanillaKey(String key) {
        return key != null && key.startsWith(VANILLA_PREFIX);
    }

    private static String vanillaKey(String id) {
        return VANILLA_PREFIX + id;
    }

    private static String rawId(String key) {
        return isVanillaKey(key) ? key.substring(VANILLA_PREFIX.length()) : key;
    }

    /**
     * Every editable key of this editor mode, in hit-test priority order: the custom widget
     * ids in mods mode, or "vanilla:id" keys in vanilla mode.
     */
    private List<String> allKeys() {
        if (vanillaMode) {
            List<String> keys = new ArrayList<>(ClientConfig.VANILLA_IDS.size());
            for (String id : ClientConfig.VANILLA_IDS) {
                keys.add(vanillaKey(id));
            }
            return keys;
        }
        return new ArrayList<>(ClientConfig.WIDGET_IDS);
    }

    private boolean isVisible(String key) {
        ClientConfig.HudProfile profile = profile();
        if (profile == null || key == null) {
            return false;
        }
        if (isVanillaKey(key)) {
            String id = rawId(key);
            if (ClientConfig.isPlannedVanilla(id)) {
                return false;
            }
            ClientConfig.VanillaElement el = profile.element(id);
            return el != null && !el.hidden;
        }
        if (AetherisMenuScreen.isPlanned(key)) {
            return false;
        }
        ClientConfig.HudWidget widget = profile.widget(key);
        return widget != null && widget.enabled;
    }

    /** On-screen bounds of an editor item in GUI pixels: {@code {x, y, w, h}}. */
    private int[] bounds(String key) {
        ClientConfig.HudProfile profile = profile();
        if (profile == null || key == null) {
            return new int[]{0, 0, 1, 1};
        }
        if (isVanillaKey(key)) {
            String id = rawId(key);
            return VanillaHud.bounds(width, height, id, profile.element(id));
        }
        return HudRenderer.widgetBounds(minecraft, config, key, profile.widget(key));
    }

    /** Bounds a vanilla element would have with the given offset and scale (no mutation). */
    private int[] vanillaBoundsAt(String id, float offsetX, float offsetY, float scale) {
        int[] box = VanillaHud.defaultBox(width, height, id);
        float[] pv = VanillaHud.pivot(box, id);
        float x = pv[0] + offsetX + (box[0] - pv[0]) * scale;
        float y = pv[1] + offsetY + (box[1] - pv[1]) * scale;
        return new int[]{
                Math.round(x),
                Math.round(y),
                Math.max(1, Math.round(box[2] * scale)),
                Math.max(1, Math.round(box[3] * scale))
        };
    }

    /** Shifts a vanilla element's offset so its bounds stay inside the canvas margins. */
    private void clampVanillaOnScreen(ClientConfig.VanillaElement el, String id) {
        int[] b = VanillaHud.bounds(width, height, id, el);
        int minX = EDGE_MARGIN;
        int maxX = Math.max(minX, width - EDGE_MARGIN - b[2]);
        int minY = EDGE_MARGIN;
        int maxY = Math.max(minY, height - EDGE_MARGIN - b[3]);
        if (b[0] < minX) {
            el.offsetX += minX - b[0];
        } else if (b[0] > maxX) {
            el.offsetX += maxX - b[0];
        }
        if (b[1] < minY) {
            el.offsetY += minY - b[1];
        } else if (b[1] > maxY) {
            el.offsetY += maxY - b[1];
        }
    }

    private int hiddenCount() {
        int hidden = 0;
        ClientConfig.HudProfile profile = profile();
        if (profile == null) {
            return 0;
        }
        if (vanillaMode) {
            for (String id : ClientConfig.VANILLA_IDS) {
                ClientConfig.VanillaElement el = profile.element(id);
                if (el != null && el.hidden && !ClientConfig.isPlannedVanilla(id)) {
                    hidden++;
                }
            }
        } else {
            for (String id : ClientConfig.WIDGET_IDS) {
                ClientConfig.HudWidget widget = profile.widget(id);
                if (widget != null && !widget.enabled && !AetherisMenuScreen.isPlanned(id)) {
                    hidden++;
                }
            }
        }
        return hidden;
    }

    // ------------------------------------------------------------------
    // Input
    // ------------------------------------------------------------------

    @Override
    public boolean mouseClicked(MouseButtonEvent event, boolean doubleClick) {
        double mx = event.x();
        double my = event.y();

        int[] done = doneRect();
        if (event.isLeftMouse() && bottomBarClear()
                && Ui.inRect(mx, my, done[0], done[1], done[2], done[3])) {
            onClose();
            return true;
        }
        if (event.isLeftMouse()) {
            // The green resize box takes priority over the element body and reaches a few
            // pixels outside the element so small items are still easy to grab.
            String hk = handleAt(mx, my);
            if (hk != null) {
                startResize(hk);
                return true;
            }
        }
        String key = itemAt(mx, my);
        if (key == null) {
            return true;
        }
        if (event.isRightMouse()) {
            hideKey(key);
            return true;
        }
        if (event.isLeftMouse()) {
            ClientConfig.HudProfile profile = profile();
            if (profile == null) {
                return true;
            }
            dragKey = key;
            lastMouseX = mx;
            lastMouseY = my;
            if (isVanillaKey(key)) {
                ClientConfig.VanillaElement el = profile.element(rawId(key));
                dragRawX = el == null ? 0.0f : el.offsetX;
                dragRawY = el == null ? 0.0f : el.offsetY;
            } else {
                ClientConfig.HudWidget dragged = profile.widget(key);
                dragRawX = dragged == null ? 0.0f : dragged.x;
                dragRawY = dragged == null ? 0.0f : dragged.y;
            }
            guideX = Float.NaN;
            guideY = Float.NaN;
            return true;
        }
        return true;
    }

    private void startResize(String key) {
        ClientConfig.HudProfile profile = profile();
        if (profile == null) {
            return;
        }
        int[] b = bounds(key);
        resizeKey = key;
        if (isVanillaKey(key)) {
            String id = rawId(key);
            ClientConfig.VanillaElement el = profile.element(id);
            if (el == null) {
                resizeKey = null;
                return;
            }
            resizeStartScale = VanillaHud.scaleOf(el);
            resizeBox = VanillaHud.defaultBox(width, height, id);
            resizePivot = VanillaHud.pivot(resizeBox, id);
        } else {
            ClientConfig.HudWidget hw = profile.widget(key);
            if (hw == null) {
                resizeKey = null;
                return;
            }
            resizeAnchorX = hw.x;
            resizeAnchorY = hw.y;
            resizeStartScale = HudRenderer.scaleOf(hw);
            resizeBaseW = Math.max(1.0f, b[2] / Math.max(0.01f, resizeStartScale));
            resizeBaseH = Math.max(1.0f, b[3] / Math.max(0.01f, resizeStartScale));
        }
    }

    private void hideKey(String key) {
        ClientConfig.HudProfile profile = profile();
        if (profile == null) {
            return;
        }
        if (isVanillaKey(key)) {
            ClientConfig.VanillaElement el = profile.element(rawId(key));
            if (el != null) {
                el.hidden = true;
            }
        } else {
            ClientConfig.HudWidget widget = profile.widget(key);
            if (widget != null) {
                widget.enabled = false; // hidden here; turn it back on in the HUD Mods tab
            }
        }
        if (key.equals(dragKey)) {
            dragKey = null;
        }
        if (key.equals(resizeKey)) {
            resizeKey = null;
        }
        guideX = Float.NaN;
        guideY = Float.NaN;
    }

    @Override
    public boolean mouseDragged(MouseButtonEvent event, double dragX, double dragY) {
        double mx = event.x();
        double my = event.y();
        ClientConfig.HudProfile profile = profile();
        if (profile == null) {
            return false;
        }

        if (resizeKey != null) {
            if (isVanillaKey(resizeKey)) {
                ClientConfig.VanillaElement el = profile.element(rawId(resizeKey));
                if (el == null) {
                    resizeKey = null;
                    return false;
                }
                float ratioX = -1.0f;
                float ratioY = -1.0f;
                float dx = resizeBox[0] + resizeBox[2] - resizePivot[0];
                float dy = resizeBox[1] + resizeBox[3] - resizePivot[1];
                if (dx > 0.5f) {
                    ratioX = (float) ((mx - el.offsetX - resizePivot[0]) / dx);
                }
                if (dy > 0.5f) {
                    ratioY = (float) ((my - el.offsetY - resizePivot[1]) / dy);
                }
                float ratio = Math.max(ratioX, ratioY);
                if (ratio <= 0.0f) {
                    return true;
                }
                el.scale = snapScale(resizeStartScale * ratio);
                clampVanillaOnScreen(el, rawId(resizeKey));
                return true;
            }
            ClientConfig.HudWidget widget = profile.widget(resizeKey);
            if (widget == null) {
                resizeKey = null;
                return false;
            }
            float baseW = Math.max(1.0f, resizeBaseW * resizeStartScale);
            float baseH = Math.max(1.0f, resizeBaseH * resizeStartScale);
            float ratioW = (float) ((mx - resizeAnchorX) / baseW);
            float ratioH = (float) ((my - resizeAnchorY) / baseH);
            float ratio = Math.max(ratioW, ratioH);
            float next = snapScale(resizeStartScale * ratio);
            // Never let the widget grow past the right or bottom screen edge.
            float maxByW = (width - EDGE_MARGIN - resizeAnchorX) / Math.max(1.0f, resizeBaseW);
            float maxByH = (height - EDGE_MARGIN - resizeAnchorY) / Math.max(1.0f, resizeBaseH);
            float maxScale = Math.min(MAX_SCALE, Math.min(maxByW, maxByH));
            maxScale = Math.max(MIN_SCALE, maxScale);
            widget.scale = Math.max(MIN_SCALE, Math.min(maxScale, next));
            widget.x = resizeAnchorX;
            widget.y = resizeAnchorY;
            return true;
        }

        if (dragKey == null) {
            return false;
        }
        // Move the raw (unsnapped) position by the mouse delta. Snapping is applied only
        // for display and never written back to the raw position, otherwise a snapped
        // element would stick to the guide and lag behind or refuse to leave it.
        float nextX = dragRawX + (float) (mx - lastMouseX);
        float nextY = dragRawY + (float) (my - lastMouseY);
        lastMouseX = mx;
        lastMouseY = my;

        if (isVanillaKey(dragKey)) {
            String id = rawId(dragKey);
            ClientConfig.VanillaElement el = profile.element(id);
            if (el == null) {
                dragKey = null;
                return false;
            }
            dragVanilla(id, el, nextX, nextY);
            return true;
        }

        ClientConfig.HudWidget widget = profile.widget(dragKey);
        if (widget == null) {
            dragKey = null;
            return false;
        }
        int[] b = HudRenderer.widgetBounds(minecraft, config, dragKey, widget);
        int w = b[2];
        int h = b[3];
        // Widgets stay a small margin inside the screen (never flush against the left/right
        // edge), and the screen-edge snap targets use the same margin.
        float minX = (float) EDGE_MARGIN;
        float maxX = Math.max(minX, width - EDGE_MARGIN - w);
        float minY = (float) EDGE_MARGIN;
        float maxY = Math.max(minY, height - EDGE_MARGIN - h);
        float clampedX = Math.max(minX, Math.min(maxX, nextX));
        float clampedY = Math.max(minY, Math.min(maxY, nextY));
        dragRawX = clampedX;
        dragRawY = clampedY;

        // Magnetic snap: screen centre / edges and every other visible element's edges and
        // centre. Hold Shift while dragging to move freely without snapping.
        if (snapDisabled()) {
            guideX = Float.NaN;
            guideY = Float.NaN;
            widget.x = round2(clampedX);
            widget.y = round2(clampedY);
            return true;
        }
        Snap sx = snapAxis(clampedX, w, xTargets(dragKey));
        Snap sy = snapAxis(clampedY, h, yTargets(dragKey));
        float finalX = Math.max(minX, Math.min(maxX, sx.pos()));
        float finalY = Math.max(minY, Math.min(maxY, sy.pos()));
        guideX = sx.snapped() ? sx.guide() : Float.NaN;
        guideY = sy.snapped() ? sy.guide() : Float.NaN;

        widget.x = round2(finalX);
        widget.y = round2(finalY);
        return true;
    }

    private void dragVanilla(String id, ClientConfig.VanillaElement el, float nextX, float nextY) {
        float scale = VanillaHud.scaleOf(el);
        int[] b = vanillaBoundsAt(id, nextX, nextY, scale);
        float minX = (float) EDGE_MARGIN;
        float maxX = Math.max(minX, width - EDGE_MARGIN - b[2]);
        float minY = (float) EDGE_MARGIN;
        float maxY = Math.max(minY, height - EDGE_MARGIN - b[3]);
        float deltaX = Math.max(minX, Math.min(maxX, (float) b[0])) - b[0];
        float deltaY = Math.max(minY, Math.min(maxY, (float) b[1])) - b[1];
        nextX += deltaX;
        nextY += deltaY;
        dragRawX = nextX;
        dragRawY = nextY;
        b = vanillaBoundsAt(id, nextX, nextY, scale);

        if (snapDisabled()) {
            guideX = Float.NaN;
            guideY = Float.NaN;
            el.offsetX = round2(nextX);
            el.offsetY = round2(nextY);
            return;
        }
        Snap sx = snapAxis(b[0], b[2], xTargets(dragKey));
        Snap sy = snapAxis(b[1], b[3], yTargets(dragKey));
        float finalX = Math.max(minX, Math.min(maxX, sx.pos()));
        float finalY = Math.max(minY, Math.min(maxY, sy.pos()));
        guideX = sx.snapped() ? sx.guide() : Float.NaN;
        guideY = sy.snapped() ? sy.guide() : Float.NaN;

        el.offsetX = round2(nextX + (finalX - b[0]));
        el.offsetY = round2(nextY + (finalY - b[1]));
    }

    private static float round2(float value) {
        return Math.round(value * 100.0f) / 100.0f;
    }

    @Override
    public boolean mouseReleased(MouseButtonEvent event) {
        boolean wasDragging = dragKey != null || resizeKey != null;
        dragKey = null;
        resizeKey = null;
        guideX = Float.NaN;
        guideY = Float.NaN;
        return wasDragging;
    }

    @Override
    public boolean mouseScrolled(double mx, double my, double scrollX, double scrollY) {
        if (scrollY == 0.0) {
            return false;
        }
        String key = itemAt(mx, my);
        if (key == null) {
            return false;
        }
        ClientConfig.HudProfile profile = profile();
        if (profile == null) {
            return false;
        }
        float step = (float) Math.signum(scrollY) * SCALE_STEP;
        if (isVanillaKey(key)) {
            String id = rawId(key);
            ClientConfig.VanillaElement el = profile.element(id);
            if (el == null) {
                return false;
            }
            float next = VanillaHud.scaleOf(el) + step;
            next = Math.max(MIN_SCALE, Math.min(MAX_SCALE, next));
            el.scale = round2(Math.round(next / SCALE_STEP) * SCALE_STEP);
            clampVanillaOnScreen(el, id);
            return true;
        }
        ClientConfig.HudWidget widget = profile.widget(key);
        if (widget == null) {
            return false;
        }
        float next = HudRenderer.scaleOf(widget) + step;
        next = Math.max(MIN_SCALE, Math.min(MAX_SCALE, next));
        widget.scale = Math.round(next * 20.0f) / 20.0f;
        return true;
    }

    /** Topmost visible item of this editor mode under the cursor. */
    private String itemAt(double mx, double my) {
        List<String> keys = allKeys();
        for (int i = keys.size() - 1; i >= 0; i--) {
            String key = keys.get(i);
            if (!isVisible(key)) {
                continue;
            }
            int[] b = bounds(key);
            if (Ui.inRect(mx, my, b[0] - 2, b[1] - 2, b[2] + 4, b[3] + 4)) {
                return key;
            }
        }
        return null;
    }

    private String handleAt(double mx, double my) {
        List<String> keys = allKeys();
        for (int i = keys.size() - 1; i >= 0; i--) {
            String key = keys.get(i);
            if (!isVisible(key)) {
                continue;
            }
            int[] b = bounds(key);
            if (Ui.inRect(mx, my, handleHitX(b), handleHitY(b), HANDLE_HIT, HANDLE_HIT)) {
                return key;
            }
        }
        return null;
    }

    private static int handleHitX(int[] b) { return b[0] + b[2] - HANDLE_HIT / 2; }
    private static int handleHitY(int[] b) { return b[1] + b[3] - HANDLE_HIT / 2; }

    private static float snapScale(float value) {
        float clamped = Math.max(MIN_SCALE, Math.min(MAX_SCALE, value));
        float snapped = Math.round(clamped / SCALE_STEP) * SCALE_STEP;
        return Math.round(snapped * 100.0f) / 100.0f;
    }

    // ------------------------------------------------------------------
    // Snapping
    // ------------------------------------------------------------------

    private record Snap(float pos, float guide, boolean snapped) {}

    /** Picks the closest position where the element's near edge, centre or far edge hits a target. */
    private static Snap snapAxis(float proposed, int size, float[] targets) {
        Snap best = new Snap(proposed, Float.NaN, false);
        float bestDist = SNAP_DISTANCE + 0.001f;
        float[] offsets = {0.0f, size / 2.0f, size};
        for (float target : targets) {
            for (float offset : offsets) {
                float candidate = target - offset;
                float dist = Math.abs(candidate - proposed);
                if (dist < bestDist) {
                    bestDist = dist;
                    best = new Snap(candidate, target, true);
                }
            }
        }
        return best;
    }

    /** True while the sneak/Shift key is held: dragging then skips snapping entirely. */
    private boolean snapDisabled() {
        return minecraft != null && minecraft.options != null && minecraft.options.keyShift.isDown();
    }

    private float[] xTargets(String selfKey) {
        List<Float> targets = new ArrayList<>();
        // Screen: left edge, horizontal centre, right edge (all inset by EDGE_MARGIN so a
        // snapped element sits just a little inside the screen instead of flush against it).
        targets.add((float) EDGE_MARGIN);
        targets.add(width / 2.0f);
        targets.add((float) (width - EDGE_MARGIN));
        // Other visible elements: left edge, centre, right edge.
        for (String key : allKeys()) {
            if (key.equals(selfKey) || !isVisible(key)) {
                continue;
            }
            int[] b = bounds(key);
            targets.add((float) b[0]);
            targets.add(b[0] + b[2] / 2.0f);
            targets.add((float) (b[0] + b[2]));
        }
        return toArray(targets);
    }

    private float[] yTargets(String selfKey) {
        List<Float> targets = new ArrayList<>();
        // Screen: top edge, vertical centre, bottom edge.
        targets.add((float) EDGE_MARGIN);
        targets.add(height / 2.0f);
        targets.add((float) (height - EDGE_MARGIN));
        // Other visible elements: top edge, centre, bottom edge.
        for (String key : allKeys()) {
            if (key.equals(selfKey) || !isVisible(key)) {
                continue;
            }
            int[] b = bounds(key);
            targets.add((float) b[1]);
            targets.add(b[1] + b[3] / 2.0f);
            targets.add((float) (b[1] + b[3]));
        }
        return toArray(targets);
    }

    private static float[] toArray(List<Float> values) {
        float[] out = new float[values.size()];
        for (int i = 0; i < out.length; i++) {
            out[i] = values.get(i);
        }
        return out;
    }

    private int[] doneRect() {
        int w = 46;
        int h = 16;
        return new int[]{width - 10 - w, height - BOTTOM_BAR + (BOTTOM_BAR - h) / 2, w, h};
    }

    // ------------------------------------------------------------------
    // Rendering
    // ------------------------------------------------------------------

    /** True when no visible element touches the top hint strip, so the hint never covers HUD. */
    private boolean topHintClear() {
        if (dragKey != null || resizeKey != null) {
            return false;
        }
        for (String key : allKeys()) {
            if (!isVisible(key)) {
                continue;
            }
            if (bounds(key)[1] < TOP_BAR) {
                return false;
            }
        }
        return true;
    }

    /**
     * True when no visible element touches the bottom status strip and nothing is being dragged,
     * so the bottom bar never covers HUD content and never blocks moving elements to the very
     * bottom of the screen. Esc / Right Shift always leave the editor while the bar is hidden.
     */
    private boolean bottomBarClear() {
        if (dragKey != null || resizeKey != null) {
            return false;
        }
        int barY = height - BOTTOM_BAR;
        for (String key : allKeys()) {
            if (!isVisible(key)) {
                continue;
            }
            int[] b = bounds(key);
            if (b[1] + b[3] > barY) {
                return false;
            }
        }
        return true;
    }

    private int shownCount() {
        int count = 0;
        for (String key : allKeys()) {
            if (isVisible(key)) {
                count++;
            }
        }
        return count;
    }

    private static String displayName(String key) {
        return isVanillaKey(key)
                ? AetherisMenuScreen.vanillaLabel(rawId(key))
                : AetherisMenuScreen.widgetLabel(key);
    }

    private String modeTitle() {
        return vanillaMode ? "VANILLA LAYOUT" : "HUD LAYOUT";
    }

    private String topHint() {
        return "Drag to move (snaps to centre & edges, hold Shift to move freely)  ·  Green handle or scroll resizes  ·  "
                + (vanillaMode ? "Right-click hides" : "Right-click turns off");
    }

    /**
     * Skips vanilla's full-screen menu blur. It re-blurs the whole framebuffer every frame while
     * the screen is open, which is a large per-frame GPU cost for a background that is already
     * dimmed by the dark veil drawn in {@link #extractRenderState}; leaving it out keeps the
     * live game sharp and the frame rate up.
     */
    @Override
    protected void extractBlurredBackground(GuiGraphicsExtractor ex) {
        // Intentionally empty: no full-screen blur behind the dimmed veil.
    }

    @Override
    public void extractRenderState(GuiGraphicsExtractor ex) {
        int mx = ex.mouseX();
        int my = ex.mouseY();

        // Keep the world visible; just add a light veil and a layout grid over the whole
        // screen so elements can sit anywhere, including the very top and bottom edges.
        Ui.fill(ex, 0, 0, width, height, 0x520B0E16);
        for (int gx = GRID; gx < width; gx += GRID) {
            Ui.fill(ex, gx, 0, gx + 1, height, 0x0AFFFFFF);
        }
        for (int gy = GRID; gy < height; gy += GRID) {
            Ui.fill(ex, 0, gy, width, gy + 1, 0x0AFFFFFF);
        }

        // Top hint strip: drawn first and only while it does not overlap any element, so it
        // never hides HUD content or blocks moving things into the top of the screen.
        if (topHintClear()) {
            Ui.fill(ex, 0, 0, width, TOP_BAR, 0xE60D1018);
            Ui.fill(ex, 0, TOP_BAR, width, TOP_BAR + 1, Ui.BORDER_SOFT);
            // Rounded mode badge pill instead of plain text.
            String title = modeTitle();
            int badgeW = font.width(title) + 12;
            Ui.roundedFrame(ex, 8, 5, badgeW, 14, 7, Ui.ACCENT_TINT, Ui.ACCENT_DIM, 1);
            Ui.textCentered(ex, font, title, 8 + badgeW / 2, 8, Ui.ACCENT_HOVER);
            int hintX = 8 + badgeW + 8;
            int hintMax = width - hintX - 10;
            if (hintMax > 30) {
                Ui.text(ex, font, Ui.fit(font, topHint(), hintMax), hintX, 9, Ui.MUTED);
            }
        }

        // What is under the cursor? (topmost first)
        String hoverKey = itemAt(mx, my);
        String handleHoverKey = handleAt(mx, my);
        ClientConfig.HudProfile profile = profile();

        if (profile != null) {
            if (vanillaMode) {
                // Vanilla editor: realistic previews (real HUD textures + sample text) of the
                // shown vanilla elements. The live vanilla HUD is cancelled while this editor
                // is open (see VanillaHud.begin), so only these previews are on screen.
                for (String id : ClientConfig.VANILLA_IDS) {
                    String key = vanillaKey(id);
                    if (!isVisible(key)) {
                        continue;
                    }
                    int[] b = bounds(key);
                    boolean highlighted = key.equals(hoverKey) || key.equals(dragKey) || key.equals(resizeKey);
                    int pad = highlighted ? 3 : 2;
                    int radius = Math.max(3, Math.min(8, Math.min(b[2], b[3]) / 4 + 2));
                    if (highlighted) {
                        Ui.roundedFrame(ex, b[0] - pad, b[1] - pad, b[2] + pad * 2, b[3] + pad * 2,
                                radius, Ui.ACCENT_TINT, 0, 0);
                    }
                    VanillaPreview.paint(ex, font, width, height, id, b);
                    if (highlighted) {
                        Ui.roundedFrame(ex, b[0] - pad, b[1] - pad, b[2] + pad * 2, b[3] + pad * 2,
                                radius, 0, Ui.ACCENT, 1);
                    } else {
                        // Soft rounded frame so each preview reads as a draggable element.
                        Ui.roundedFrame(ex, b[0] - 1, b[1] - 1, b[2] + 2, b[3] + 2,
                                Math.max(2, Math.min(5, Math.min(b[2], b[3]) / 4)), 0, 0x59FFFFFF, 1);
                    }
                }
            } else {
                // Mods editor: mod widgets are drawn live from the draft config; the vanilla
                // HUD keeps rendering underneath. Only the active widget gets a rounded
                // accent glow + outline (no boxy outlines around idle widgets).
                for (String id : ClientConfig.WIDGET_IDS) {
                    if (!isVisible(id)) {
                        continue;
                    }
                    ClientConfig.HudWidget widget = profile.widget(id);
                    int[] b = bounds(id);
                    boolean highlighted = id.equals(hoverKey) || id.equals(dragKey) || id.equals(resizeKey);
                    HudRenderer.renderWidget(ex, minecraft, config, id, widget, true, 1.0f);
                    if (highlighted) {
                        int r = Math.max(6, Math.min(11, Math.min(b[2], b[3]) / 2 + 3));
                        Ui.roundedFrame(ex, b[0] - 4, b[1] - 4, b[2] + 8, b[3] + 8, r, Ui.ACCENT_TINT, 0, 0);
                        Ui.roundedFrame(ex, b[0] - 4, b[1] - 4, b[2] + 8, b[3] + 8, r, 0, Ui.ACCENT, 1);
                        // Subtle corner handles for Lunar-like editor feedback
                        Ui.roundedFrame(ex, b[0] - 5, b[1] - 5, 3, 3, 1, 0xFFFFFFFF, 0, 0);
                        Ui.roundedFrame(ex, b[0] + b[2] + 2, b[1] - 5, 3, 3, 1, 0xFFFFFFFF, 0, 0);
                        Ui.roundedFrame(ex, b[0] - 5, b[1] + b[3] + 2, 3, 3, 1, 0xFFFFFFFF, 0, 0);
                    }
                }
            }
        }

        // Snap guide lines while dragging.
        if (dragKey != null) {
            if (!Float.isNaN(guideX)) {
                int gx = Math.round(guideX);
                Ui.fill(ex, gx, 0, gx + 1, height, GUIDE_COLOR);
            }
            if (!Float.isNaN(guideY)) {
                int gy = Math.round(guideY);
                Ui.fill(ex, 0, gy, width, gy + 1, GUIDE_COLOR);
            }
        }

        // Rounded green resize handle on the hovered or currently resized element.
        String boxKey = resizeKey != null ? resizeKey : (handleHoverKey != null ? handleHoverKey : hoverKey);
        if (boxKey != null && isVisible(boxKey)) {
            int[] b = bounds(boxKey);
            float scale = 1.0f;
            if (profile != null) {
                if (isVanillaKey(boxKey)) {
                    scale = VanillaHud.scaleOf(profile.element(rawId(boxKey)));
                } else {
                    scale = HudRenderer.scaleOf(profile.widget(boxKey));
                }
            }
            boolean active = resizeKey != null || handleHoverKey != null;
            int hs = HANDLE_SIZE + (active ? 2 : 0);
            int hx = b[0] + b[2] - hs / 2;
            int hy = b[1] + b[3] - hs / 2;
            int hr = hs / 2;
            Ui.roundedFrame(ex, hx - 2, hy - 2, hs + 4, hs + 4, hr + 2,
                    0xCC0B0E15, active ? 0x99FFFFFF : 0x44FFFFFF, 1);
            Ui.roundedFrame(ex, hx, hy, hs, hs, hr,
                    active ? Ui.GREEN : 0xCC49D68A, active ? 0xFFFFFFFF : 0x9949D68A, 1);
            if (resizeKey != null) {
                String scaleText = String.format(Locale.ROOT, "%.2fx", scale);
                int tw = font.width(scaleText);
                int tx = Math.max(6, Math.min(width - tw - 6, hx + hs + 7));
                int ty = Math.max(5, Math.min(height - 13, hy + hs / 2 - 4));
                Ui.roundedFrame(ex, tx - 4, ty - 2, tw + 8, 13, 6, 0xE60B0E15, 0x9949D68A, 1);
                Ui.text(ex, font, scaleText, tx, ty + 1, Ui.GREEN);
            }
        }

        // Bottom bar (status + Done) floats over the screen and only while no element is
        // there, so elements can be placed all the way to the bottom edge.
        if (bottomBarClear()) {
            renderBottomBar(ex, mx, my, hoverKey);
        }
    }

    private void renderBottomBar(GuiGraphicsExtractor ex, int mx, int my, String hoverKey) {
        Font font = this.font;

        int barY = height - BOTTOM_BAR;
        Ui.fill(ex, 0, barY, width, height, 0xE60D1018);
        Ui.fill(ex, 0, barY, width, barY + 1, Ui.BORDER_SOFT);
        int[] done = doneRect();

        // Rounded mode badge pill on the left (matches the top strip).
        String title = modeTitle();
        int badgeW = font.width(title) + 12;
        int badgeY = barY + (BOTTOM_BAR - 14) / 2;
        Ui.roundedFrame(ex, 8, badgeY, badgeW, 14, 7, Ui.ACCENT_TINT, Ui.ACCENT_DIM, 1);
        Ui.textCentered(ex, font, title, 8 + badgeW / 2, badgeY + 3, Ui.ACCENT_HOVER);
        int hintX = 8 + badgeW + 10;

        // Rounded status chips to the left of the Done button.
        int right = done[0] - 8;
        String chip = config.enabled ? null : "HUD is disabled";
        if (chip == null && hiddenCount() > 0) {
            chip = hiddenCount() + " hidden";
        }
        if (chip != null) {
            int cw = font.width(chip) + 12;
            int cx = right - cw;
            if (cx > hintX) {
                Ui.roundedFrame(ex, cx, badgeY, cw, 14, 7,
                        config.enabled ? 0xFF1B2234 : 0x33FBBF4C, 0, 0);
                Ui.textCentered(ex, font, chip, cx + cw / 2, badgeY + 3, config.enabled ? Ui.MUTED : Ui.AMBER);
                right = cx - 8;
            }
        }

        int textMax = right - hintX;
        if (textMax > 30) {
            String left;
            int color;
            ClientConfig.HudProfile profile = profile();
            if (hoverKey != null && profile != null) {
                if (isVanillaKey(hoverKey)) {
                    ClientConfig.VanillaElement el = profile.element(rawId(hoverKey));
                    left = displayName(hoverKey)
                            + "  ·  " + String.format(Locale.ROOT, "%.2fx", VanillaHud.scaleOf(el))
                            + "  ·  X " + Math.round(el == null ? 0.0f : el.offsetX)
                            + "  Y " + Math.round(el == null ? 0.0f : el.offsetY);
                } else {
                    ClientConfig.HudWidget w = profile.widget(hoverKey);
                    left = displayName(hoverKey)
                            + "  ·  " + String.format(Locale.ROOT, "%.2fx", w == null ? 1.0f : w.scale)
                            + "  ·  X " + Math.round(w == null ? 0.0f : w.x)
                            + "  Y " + Math.round(w == null ? 0.0f : w.y);
                }
                color = Ui.TEXT_DIM;
            } else if (shownCount() == 0) {
                left = vanillaMode
                        ? "Nothing is shown here. Turn vanilla elements back on in the Vanilla HUD tab, then come back."
                        : "Nothing is shown here. Turn HUD mods on in the Mods tab, then come back.";
                color = Ui.AMBER;
            } else {
                left = "Drag to move (hold Shift to skip snapping)  ·  green handle resizes  ·  "
                        + (vanillaMode ? "right-click hides" : "right-click turns off");
                color = Ui.MUTED;
            }
            Ui.text(ex, font, Ui.fit(font, left, textMax), hintX, barY + 9, color);
        }
        Ui.drawButton(ex, font, "Done", done[0], done[1], done[2], done[3], mx, my, true, false);
    }
}
