package dev.aetheris.client.gui;

import com.mojang.blaze3d.platform.InputConstants;
import dev.aetheris.client.AetherisClientMod;
import dev.aetheris.client.config.ClientConfig;
import dev.aetheris.client.hud.HudRenderer;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.input.CharacterEvent;
import net.minecraft.client.input.KeyEvent;
import net.minecraft.client.input.MouseButtonEvent;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.network.chat.Component;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/**
 * Lunar-style in-game client menu, opened with Right Shift while in a world (the open key can
 * be changed in Settings).
 *
 * <p>Everything is drawn and hit-tested by hand (no vanilla widgets) on top of the live game,
 * dimmed by a dark veil (the vanilla full-screen blur is skipped so the menu stays fast). Tabs:</p>
 * <ul>
 *   <li><b>Mods</b> (HUD Mods): three columns - search + category pills + the master HUD
 *       switch (and the profile being edited) on the left, scrollable mod cards with on/off
 *       switches and favourites (star) in the middle, and a live preview + style settings of
 *       the selected mod on the right (box scale, text scale, position, text/backdrop/border
 *       colours, opacity, border thickness, corner radius, padding, backdrop / shadow / chroma
 *       and the Server Stats / keystroke line toggles).</li>
 *   <li><b>Edit HUD</b> (corner button in the top bar): opens {@link HudEditorScreen} to drag,
 *       resize and place every HUD mod widget.</li>
 *   <li><b>Vanilla HUD</b>: the game's own HUD elements (hotbar, health, hunger, armor, air,
 *       selected item, action bar, title, boss bar, effects, scoreboard, chat, tab list,
 *       subtitles) can be hidden, moved and scaled per profile via real Mixin hooks.</li>
 *   <li><b>Edit Vanilla</b> (corner button in the top bar, beside Edit HUD): opens the
 *       vanilla-only layout editor ({@code new HudEditorScreen(this, true)}), which draws
 *       realistic previews (real hotbar texture, hearts, armor, drumsticks, bubbles, ...)
 *       instead of placeholder squares.</li>
 *   <li><b>Profiles</b>: HUD layouts. The first profile is the default; profiles with a server
 *       address switch on automatically when that server is joined; automatic switching can
 *       be overridden by pinning a profile.</li>
 *   <li><b>PvP</b> / <b>Survival</b>: gameplay modules.</li>
 *   <li><b>Settings</b>: rebind the menu / zoom / toggle-HUD keys, copy or paste the config
 *       JSON, and reset everything to defaults.</li>
 * </ul>
 *
 * <p>Edits go to a draft copy and are written to {@code config/aetheris-client.json} when the
 * menu closes (Done, Esc or Right Shift).</p>
 */
public final class AetherisMenuScreen extends Screen {
    private static final int TAB_HUD = 0;
    private static final int TAB_VANILLA = 1;
    private static final int TAB_PROFILES = 2;
    private static final int TAB_PVP = 3;
    private static final int TAB_SURVIVAL = 4;
    private static final int TAB_SETTINGS = 5;
    /**
     * Top bar entries, left to right: the six tabs plus the HUD mods editor shortcut
     * ({@code -1}). Both layout editors also have their own accent pills in the top-right corner
     * of the header ("Edit Vanilla" and "Edit HUD").
     */
    private static final String[] TOP_LABELS = {
            "Mods", "Vanilla HUD", "PvP", "Survival", "Profiles", "Settings"
    };
    private static final String[] TOP_LABELS_COMPACT = {
            "Mods", "Vanilla", "PvP", "Survival", "Profiles", "Settings"
    };
    private static final String[] TOP_LABELS_SHORT = {
            "Mods", "Van", "PvP", "Surv", "Prof", "Set"
    };
    private static final int[] TOP_TABS = {
            TAB_HUD, TAB_VANILLA, TAB_PVP, TAB_SURVIVAL, TAB_PROFILES, TAB_SETTINGS
    };
    private static final String EDIT_HUD_LABEL = "Edit HUD";
    private static final String EDIT_VANILLA_LABEL = "Edit Vanilla";
    private static final String BRAND_NAME = "AETHERIS";
    private static final String BRAND_SUFFIX = "CLIENT";
    private static final float SCALE_STEP = 0.05f;
    private static final float OPACITY_STEP = 0.05f;
    private static final int PROFILE_ROW_H = 15;

    private final ClientConfig original;
    /** Editable draft shared with the HUD editor screen; saved on close. */
    ClientConfig working;
    private int tab = TAB_HUD;
    private String selectedWidget = "keystrokes";
    private String selectedVanilla = "hotbar";
    /** Two-click guard for "Reset vanilla HUD" on the Vanilla HUD tab. */
    private boolean vanillaResetConfirm = false;
    /** Index into {@code working.profiles} of the profile the HUD / Vanilla tabs edit. */
    private int profileIndex;
    private String status;
    private int statusColor = Ui.MUTED;
    /** True while the PvP tab's crosshair size bar is being dragged. */
    private boolean pvpSizeDrag;

    // HUD Mods tab: search, category filter and scroll position.
    private String searchQuery = "";
    private boolean searchFocused = false;
    private int categoryIndex = 0;
    private int listScroll = 0;

    // Profiles tab.
    private int profileScroll = 0;
    /** 0 = no text field focused, 1 = profile name field, 2 = server address field. */
    private int profileField = 0;

    // Settings tab.
    /** 0 = not capturing, 1 = menu key, 2 = zoom key, 3 = toggle HUD key. */
    private int listeningKey = 0;
    private boolean resetConfirm = false;

    public AetherisMenuScreen() {
        super(Component.literal("Aetheris Client Menu"));
        this.original = AetherisClientMod.getConfig().copy();
        this.working = this.original.copy();
        this.profileIndex = indexOfProfile(working.profileForCurrentServer());
    }

    // ------------------------------------------------------------------
    // Lifecycle
    // ------------------------------------------------------------------

    /** Done / Esc / Right Shift: write the draft to disk, apply it live and close. */
    private void closeAndSave() {
        if (working.profiles != null) {
            for (ClientConfig.HudProfile profile : working.profiles) {
                if (profile == null) {
                    continue;
                }
                if (profile.name != null) {
                    profile.name = profile.name.trim();
                }
                if (profile.server != null) {
                    profile.server = profile.server.trim();
                }
            }
        }
        if (AetherisClientMod.applyConfig(working)) {
            super.onClose();
        } else {
            status = "Could not write config/aetheris-client.json";
            statusColor = Ui.RED;
        }
    }

    @Override
    public void onClose() {
        closeAndSave();
    }

    private void revert() {
        working = original.copy();
        profileIndex = indexOfProfile(working.profileForCurrentServer());
        searchQuery = "";
        searchFocused = false;
        categoryIndex = 0;
        listScroll = 0;
        profileScroll = 0;
        profileField = 0;
        listeningKey = 0;
        resetConfirm = false;
        vanillaResetConfirm = false;
        status = "Reverted to the saved config";
        statusColor = Ui.MUTED;
    }

    private int indexOfProfile(ClientConfig.HudProfile profile) {
        if (profile != null && working.profiles != null) {
            for (int i = 0; i < working.profiles.size(); i++) {
                if (working.profiles.get(i) == profile || (working.profiles.get(i) != null
                        && working.profiles.get(i).id != null
                        && working.profiles.get(i).id.equals(profile.id))) {
                    return i;
                }
            }
        }
        return 0;
    }

    private void clampProfileIndex() {
        if (working.profiles == null || working.profiles.isEmpty()) {
            working.ensureDefaults();
        }
        if (profileIndex < 0) {
            profileIndex = 0;
        }
        if (profileIndex >= working.profiles.size()) {
            profileIndex = working.profiles.size() - 1;
        }
    }

    /** The profile the HUD Mods / Vanilla HUD tabs and the layout editor edit. */
    ClientConfig.HudProfile editingProfile() {
        if (working.profiles == null || working.profiles.isEmpty()) {
            working.ensureDefaults();
        }
        clampProfileIndex();
        return working.profiles.get(profileIndex);
    }

    private boolean textFieldFocused() {
        return tab == TAB_HUD && searchFocused || tab == TAB_PROFILES && profileField != 0;
    }

    @Override
    public boolean keyPressed(KeyEvent event) {
        // Capturing a new keybind (Settings tab): the next key press becomes the binding.
        if (listeningKey != 0) {
            if (event.isEscape()) {
                listeningKey = 0;
                status = "Key capture cancelled";
                statusColor = Ui.MUTED;
                return true;
            }
            int code = event.key();
            if (code >= 340 && code <= 347) {
                return true; // ignore bare modifier keys (Shift/Ctrl/Alt) while capturing
            }
            assignKey(listeningKey, code);
            listeningKey = 0;
            return true;
        }
        if (event.isEscape()) {
            if (textFieldFocused() || profileField != 0 || searchFocused) {
                searchFocused = false;
                profileField = 0;
                return true;
            }
            closeAndSave();
            return true;
        }
        if (event.key() == InputConstants.KEY_RSHIFT) {
            closeAndSave();
            return true;
        }
        if (textFieldFocused()) {
            if (event.key() == InputConstants.KEY_BACKSPACE) {
                backspaceFocusedField();
                return true;
            }
            return true; // typing: swallow other keys so nothing else reacts while editing text
        }
        return super.keyPressed(event);
    }

    @Override
    public boolean charTyped(CharacterEvent event) {
        int cp = event.codepoint();
        if (cp < 32 || cp == 127) {
            return false;
        }
        String typed = event.codepointAsString();
        if (searchFocused && tab == TAB_HUD) {
            if (searchQuery.length() < 24) {
                searchQuery += typed;
                listScroll = 0;
            }
            return true;
        }
        if (profileField != 0 && tab == TAB_PROFILES) {
            ClientConfig.HudProfile profile = editingProfile();
            if (profileField == 1) {
                if (profile.name == null) {
                    profile.name = "";
                }
                if (profile.name.length() < 28) {
                    profile.name += typed;
                }
            } else {
                if (profile.server == null) {
                    profile.server = "";
                }
                if (profile.server.length() < 64) {
                    profile.server += typed;
                }
            }
            return true;
        }
        return super.charTyped(event);
    }

    private void backspaceFocusedField() {
        if (searchFocused && tab == TAB_HUD) {
            if (!searchQuery.isEmpty()) {
                searchQuery = searchQuery.substring(0, searchQuery.length() - 1);
                listScroll = 0;
            }
            return;
        }
        if (profileField == 1 && tab == TAB_PROFILES) {
            ClientConfig.HudProfile profile = editingProfile();
            if (profile.name != null && !profile.name.isEmpty()) {
                profile.name = profile.name.substring(0, profile.name.length() - 1);
            }
        } else if (profileField == 2 && tab == TAB_PROFILES) {
            ClientConfig.HudProfile profile = editingProfile();
            if (profile.server != null && !profile.server.isEmpty()) {
                profile.server = profile.server.substring(0, profile.server.length() - 1);
            }
        }
    }

    private void assignKey(int slot, int code) {
        if (working.keybinds == null) {
            working.keybinds = new ClientConfig.Keybinds();
        }
        ClientConfig.Keybinds kb = working.keybinds;
        String action;
        switch (slot) {
            case 1 -> { kb.menu = code; action = "Menu key"; }
            case 2 -> { kb.zoom = code; action = "Zoom key"; }
            default -> { kb.toggleHud = code; action = "Toggle HUD key"; }
        }
        status = action + " set to " + AetherisClientMod.keyName(code);
        statusColor = Ui.GREEN;
    }

    // ------------------------------------------------------------------
    // Layout (all rectangles are in GUI pixels and shared by draw + input)
    // ------------------------------------------------------------------

    // Floating rounded panel, centred and capped like a modern client menu. Every rectangle in
    // the menu derives from these bounds, so all tabs adapt to the window size.
    private int panelW() { return Math.max(200, Math.min(width - 12, 780)); }
    private int panelH() { return Math.max(160, Math.min(height - 12, 490)); }
    private int panelX0() { return Math.max(6, (width - panelW()) / 2); }
    private int panelY0() { return Math.max(6, (height - panelH()) / 2); }
    private int panelX1() { return panelX0() + panelW(); }
    private int panelY1() { return panelY0() + panelH(); }
    /** Top bar height: one row (wordmark + tabs) or two rows when the window is narrow. */
    private int topBarH() { return topTabsBelow() ? 46 : 28; }
    private int contentX0() { return panelX0() + 8; }
    private int contentX1() { return panelX1() - 8; }
    private int contentW() { return Math.max(60, contentX1() - contentX0()); }
    private int headerY() { return panelY0() + 6; }
    private int bodyY() { return panelY0() + topBarH() + 6; }
    private int footerH() { return 16; }
    private int footerY() { return panelY1() - 6 - footerH(); }
    private int bodyBottom() { return footerY() - 6; }
    private int bodyH() { return Math.max(40, bodyBottom() - bodyY()); }

    // Top bar: AETHERIS CLIENT wordmark + pill tabs -----------------------

    private int brandWidth() { return 21 + font.width(BRAND_NAME) + 4 + font.width(BRAND_SUFFIX); }

    /** "Edit HUD" pill anchored in the top-right corner of the header (opens the mods editor). */
    private int[] editHudRect() {
        int w = font.width(EDIT_HUD_LABEL) + 20;
        return new int[]{contentX1() - w, panelY0() + 6, w, 16};
    }

    /** "Edit Vanilla" pill beside it in the corner (opens the vanilla-only editor). */
    private int[] editVanillaRect() {
        int w = font.width(EDIT_VANILLA_LABEL) + 20;
        int hudX = editHudRect()[0];
        return new int[]{hudX - 4 - w, panelY0() + 6, w, 16};
    }

    /** Horizontal space reserved on the right of the tab row for both corner editor pills. */
    private int topTabsReserved() { return contentX1() - editVanillaRect()[0] + 8; }

    private int topTabsWidth(String[] labels) {
        int total = (labels.length - 1) * 2;
        for (String label : labels) {
            total += font.width(label) + 14;
        }
        return total;
    }

    private boolean topLabelsFit(String[] labels, int avail) {
        return topTabsWidth(labels) <= avail;
    }

    /** Tabs drop to a second row when even the compact labels do not fit beside the wordmark. */
    private boolean topTabsBelow() {
        int avail = contentX1() - topTabsReserved() - (contentX0() + brandWidth() + 8);
        return !topLabelsFit(TOP_LABELS, avail) && !topLabelsFit(TOP_LABELS_COMPACT, avail);
    }

    /** Full tab labels when they fit next to the brand, compact or short ones on narrow windows. */
    private String[] topTabLabels() {
        int avail = contentX1() - topTabsReserved() - (contentX0() + brandWidth() + 8);
        if (topTabsBelow()) {
            return topLabelsFit(TOP_LABELS_COMPACT, contentW()) ? TOP_LABELS_COMPACT : TOP_LABELS_SHORT;
        }
        return topLabelsFit(TOP_LABELS, avail) ? TOP_LABELS : TOP_LABELS_COMPACT;
    }

    private int topTabRowY() { return topTabsBelow() ? panelY0() + topBarH() - 22 : panelY0() + 6; }

    private int[] topTabRect(int index) {
        String[] labels = topTabLabels();
        int x = topTabsBelow() ? contentX0() : contentX0() + brandWidth() + 8;
        for (int i = 0; i < index; i++) {
            x += font.width(labels[i]) + 14 + 2;
        }
        return new int[]{x, topTabRowY(), font.width(labels[index]) + 14, 16};
    }

    private int[] doneButtonRect() {
        int w = 46;
        return new int[]{contentX1() - w, footerY(), w, footerH()};
    }

    private int[] revertButtonRect() {
        int w = 46;
        int[] done = doneButtonRect();
        return new int[]{done[0] - 4 - w, footerY(), w, footerH()};
    }

    // Shared list / details columns (Vanilla HUD and Profiles tabs) ------

    private int listW() { return Ui.clamp(Math.round(contentW() * 0.30f), 96, 180); }
    private int detailsX() { return contentX0() + listW() + 8; }
    private int propsW() { return Math.max(56, contentX1() - propsX()); }

    // HUD Mods tab: categories column, mod cards, properties column ------

    private int col1W() { return Ui.clamp(Math.round(contentW() * 0.18f), 78, 132); }
    private int col3W() { return Ui.clamp(Math.round(contentW() * 0.30f), 140, 236); }
    private int col2X() { return contentX0() + col1W() + 6; }
    private int col2W() { return Math.max(64, contentX1() - col3W() - 6 - col2X()); }
    private int col3X() { return contentX1() - col3W(); }
    /** Details pane x: the right column on the HUD Mods tab, beside the list on the others. */
    private int propsX() { return tab == TAB_HUD ? col3X() : detailsX(); }

    private int[] searchRect() { return new int[]{contentX0(), bodyY(), col1W(), 16}; }
    private int catTop() { return bodyY() + 22; }
    private int[] hudEnabledRect() { return new int[]{contentX0(), bodyBottom() - 20, col1W(), 20}; }
    /** Profile caption just above the master HUD switch in the left column. */
    private int profileTagY() { return hudEnabledRect()[1] - 12; }
    private int catAreaH() { return Math.max(28, profileTagY() - 4 - catTop()); }
    private int categoryRowH() {
        int count = ClientConfig.CATEGORIES.length;
        return Ui.clamp((catAreaH() - (count - 1) * 2) / count, 9, 16);
    }
    private int categoryGap() { return categoryRowH() >= 14 ? 2 : 0; }
    private int[] categoryRowRect(int index) {
        int rh = categoryRowH();
        return new int[]{contentX0(), catTop() + index * (rh + categoryGap()), col1W(), rh};
    }

    private int modCardH() { return Ui.clamp((bodyH() - 2) / 7, 20, 30); }
    private int rowsTop() { return bodyY(); }
    private int visibleRows() { return Math.max(1, (bodyBottom() - rowsTop()) / modCardH()); }
    private int[] listRowRect(int visualIndex) {
        int h = modCardH();
        return new int[]{col2X(), rowsTop() + visualIndex * h, col2W(), h - 2};
    }
    private int modSwitchX(int[] row) { return row[0] + row[2] - 6 - Ui.SWITCH_W; }
    private int modSwitchY(int[] row) { return row[1] + (row[3] - Ui.SWITCH_H) / 2; }

    private boolean starHit(double mx, double my, int[] row) {
        int swX = modSwitchX(row);
        return Ui.inRect(mx, my, swX - 16, row[1], 14, row[3]);
    }

    /** Widgets shown in the list for the current search text and category. */
    private List<String> filteredWidgets() {
        String query = searchQuery.trim().toLowerCase(Locale.ROOT);
        List<String> out = new ArrayList<>();
        ClientConfig.HudProfile profile = editingProfile();
        for (String id : ClientConfig.WIDGET_IDS) {
            if (categoryIndex == 1) {
                ClientConfig.HudWidget widget = profile.widget(id);
                if (widget == null || !widget.favorite) {
                    continue;
                }
            } else if (categoryIndex >= 2 && ClientConfig.widgetCategory(id) != categoryIndex) {
                continue;
            }
            if (!query.isEmpty()) {
                String label = widgetLabel(id).toLowerCase(Locale.ROOT);
                if (!label.contains(query) && !id.toLowerCase(Locale.ROOT).contains(query)) {
                    continue;
                }
            }
            out.add(id);
        }
        // Block Outlines is not a HUD widget (it recolours the in-world target outline) but it
        // lives in this list as a card; its switches read and write PvpConfig directly.
        String blockOutlines = ClientConfig.BLOCK_OUTLINES_ID;
        if (categoryIndex == 0 || categoryIndex == ClientConfig.widgetCategory(blockOutlines)) {
            boolean matches = query.isEmpty()
                    || widgetLabel(blockOutlines).toLowerCase(Locale.ROOT).contains(query)
                    || blockOutlines.toLowerCase(Locale.ROOT).contains(query);
            if (matches) {
                out.add(blockOutlines);
            }
        }
        return out;
    }

    private int[] scrollbarRect() {
        int trackH = visibleRows() * modCardH();
        return new int[]{col2X() + col2W() + 1, rowsTop(), 2, Math.max(1, trackH - 2)};
    }

    // Vanilla HUD tab list -----------------------------------------------

    private int vanillaRowH() {
        return Ui.clamp((bodyH() - 2) / ClientConfig.VANILLA_IDS.size(), 10, 14);
    }

    private int vanillaRowY(int index) { return bodyY() + index * vanillaRowH(); }

    private int[] vanillaRowRect(int index) {
        return new int[]{contentX0(), vanillaRowY(index), listW(), vanillaRowH() - 1};
    }
    private int vanillaSwitchX(int[] row) { return row[0] + row[2] - 5 - Ui.SWITCH_W; }
    private int vanillaSwitchY(int[] row) { return row[1] + (row[3] - Ui.SWITCH_H) / 2; }

    // Property rows on the right side of the HUD Mods / Vanilla HUD tabs
    private static final int PROP_SCALE = 0;
    private static final int PROP_TEXT_SCALE = 1;
    private static final int PROP_X = 2;
    private static final int PROP_Y = 3;
    private static final int PROP_TEXT_COLOR = 4;
    private static final int PROP_BG_COLOR = 5;
    private static final int PROP_OPACITY = 6;
    private static final int PROP_BORDER_COLOR = 7;
    private static final int PROP_BORDER = 8;
    private static final int PROP_RADIUS = 9;
    private static final int PROP_PADDING = 10;
    private static final int PROP_TOGGLES = 11;
    /** First widget-specific option row (colours, alignment, per-widget line toggles). */
    private static final int PROP_OPTIONS = 12;
    private static final String[] STYLE_TOGGLES = {"Bg", "Shadow", "Chroma"};
    private static final int OPT_TOGGLE = 0;
    private static final int OPT_SWATCH = 1;
    private static final int OPT_ALIGN = 2;
    private static final String[] ALIGN_NAMES = {"Left", "Center", "Right"};

    /**
     * One widget-specific property row shown below the shared style rows: a toggle, a colour
     * swatch row or the text-alignment cycle. Getters/setters write straight into the draft
     * {@link ClientConfig.HudWidget}, so every option is live and saved with the config.
     */
    private record WidgetOption(
            int kind,
            String label,
            java.util.function.BooleanSupplier getter,
            java.util.function.Consumer<Boolean> setter,
            java.util.function.Supplier<String> textGetter,
            java.util.function.Consumer<String> textSetter
    ) {
        static WidgetOption toggle(String label, java.util.function.BooleanSupplier getter,
                                   java.util.function.Consumer<Boolean> setter) {
            return new WidgetOption(OPT_TOGGLE, label, getter, setter, null, null);
        }

        static WidgetOption swatch(String label, java.util.function.Supplier<String> getter,
                                   java.util.function.Consumer<String> setter) {
            return new WidgetOption(OPT_SWATCH, label, null, null, getter, setter);
        }

        static WidgetOption align(java.util.function.IntSupplier getter, Runnable cycle) {
            return new WidgetOption(OPT_ALIGN, "Align", null, null,
                    () -> ALIGN_NAMES[Math.floorMod(getter.getAsInt(), ALIGN_NAMES.length)],
                    ignored -> cycle.run());
        }
    }
    private static final String LABEL_TEXT_COLOR = "Text";
    private static final String LABEL_BG_COLOR = "Backdrop";
    private static final String LABEL_BORDER_COLOR = "Border";

    // Vanilla tab property rows
    private static final int VPROP_SHOWN = 0;
    private static final int VPROP_SCALE = 1;
    private static final int VPROP_X = 2;
    private static final int VPROP_Y = 3;

    private int propTopY() { return bodyY() + 2; }
    /** Live preview box at the top of the HUD Mods properties (only when there is room). */
    private int propPreviewH() { return tab == TAB_HUD && bodyH() >= 250 ? 42 : 0; }
    private int propDescH() { return propPreviewH() > 0 ? 12 : 0; }
    private int propsRowTop() {
        return propTopY() + 12 + (propPreviewH() > 0 ? propPreviewH() + 4 + propDescH() : 0);
    }
    private int propRowCount() {
        if (tab == TAB_VANILLA) {
            return 4;
        }
        return propSharedCount() + widgetOptions(selectedWidget, editingProfile().widget(selectedWidget)).size();
    }

    /** Number of shared property rows shown before the widget-specific options. */
    private int propSharedCount() {
        return PROP_OPTIONS;
    }

    /** Row index of shared property {@code propId} as laid out on screen, or -1 when out of range. */
    private int propRow(int propId) {
        return propId >= 0 && propId < PROP_OPTIONS ? propId : -1;
    }

    private int propRowH() {
        int available = bodyBottom() - 2 - propsRowTop();
        return Ui.clamp(available / propRowCount(), 9, 15);
    }
    private int propRowY(int index) { return index < 0 ? -10000 : propsRowTop() + index * propRowH(); }
    private int propTextY(int index) { return propRowY(index) + Math.max(0, (propRowH() - 9) / 2); }
    private int propStepperH() { return Math.min(13, propRowH() - 1); }
    private int propStepperW() { return Math.max(40, Math.min(92, propsW() - 46)); }
    private int propStepperX() { return propsX() + propsW() - propStepperW(); }

    private int swatchRowX(String label) { return propsX() + font.width(label) + 6; }
    private int swatchRowStep(String label) { return Ui.swatchStep(propsX() + propsW() - swatchRowX(label)); }
    private int swatchRowY(int rowIndex, int step) {
        int size = Ui.swatchSize(step);
        return propRowY(rowIndex) + Math.max(0, (propRowH() - size) / 2);
    }

    /** Preset hex under the cursor on a swatch row, or null. */
    private String swatchClicked(double mx, double my, int rowIndex, String label) {
        int step = swatchRowStep(label);
        if (step <= 0) {
            return null;
        }
        int size = Ui.swatchSize(step);
        int y = swatchRowY(rowIndex, step);
        for (int i = 0; i < Ui.COLOR_PRESETS.length; i++) {
            int cx = swatchRowX(label) + i * step;
            if (Ui.inRect(mx, my, cx, y, size, size)) {
                return Ui.COLOR_PRESETS[i];
            }
        }
        return null;
    }

    private int widgetOptionRow(int optionIndex) { return propSharedCount() + optionIndex; }

    /** Rounded value pill of the "Align" row (click cycles Left -> Center -> Right). */
    private int[] optionCycleRect(int rowIndex) {
        int w = Math.max(30, Math.min(propsW() - font.width("Align") - 8, font.width("Center") + 16));
        int h = Ui.clamp(propRowH() - 1, 9, 12);
        return new int[]{propsX() + propsW() - w, propRowY(rowIndex) + Math.max(0, (propRowH() - h) / 2), w, h};
    }

    /**
     * Widget-specific property rows: keystroke colours + extra key rows, text alignment and the
     * per-widget line options (labels, decimals, seconds, 24-hour clock, durability, timers,
     * yaw, waypoint details, ...). Every row writes to the draft widget it was built for.
     */
    private List<WidgetOption> widgetOptions(String id, ClientConfig.HudWidget w) {
        List<WidgetOption> opts = new ArrayList<>();
        if (w == null || isPlanned(id)) {
            return opts;
        }
        switch (id) {
            case "keystrokes" -> {
                opts.add(WidgetOption.swatch("Press", () -> w.pressColor, v -> w.pressColor = v));
                opts.add(WidgetOption.toggle("Show CPS", w::showsKeystrokesCps, v -> w.keystrokesCps = v));
                opts.add(WidgetOption.toggle("Show Mouse", w::showsKeystrokesMouse, v -> w.keystrokesMouse = v));
                opts.add(WidgetOption.toggle("Space bar", w::showsKeystrokesSpace, v -> w.keystrokesSpace = v));
            }
            case "fpsCounter" -> opts.add(WidgetOption.toggle("FPS label", w::labelOn, v -> w.showLabel = v));
            case "cpsCounter" -> opts.add(WidgetOption.toggle("CPS label", w::labelOn, v -> w.showLabel = v));
            case "pingDisplay" -> opts.add(WidgetOption.toggle("ms label", w::labelOn, v -> w.showLabel = v));
            case "serverInfo" -> {
                opts.add(WidgetOption.toggle("Server IP", w::showAddress, v -> w.showAddress = v));
                opts.add(WidgetOption.toggle("Ping", w::showPing, v -> w.showPing = v));
                opts.add(WidgetOption.toggle("Players", w::showPlayers, v -> w.showPlayers = v));
            }
            case "armorStatus" -> {
                opts.add(WidgetOption.toggle("Item icons", w::itemIconOn, v -> w.showItemIcon = v));
                opts.add(WidgetOption.toggle("Durability", w::durabilityOn, v -> w.showDurability = v));
                opts.add(WidgetOption.toggle("Percent", w::percentOn, v -> w.showPercent = v));
            }
            case "potionEffects" -> {
                opts.add(WidgetOption.toggle("Effect icons", w::effectIconOn, v -> w.showEffectIcon = v));
                opts.add(WidgetOption.toggle("Timers", w::timersOn, v -> w.showTimers = v));
            }
            case "comboCounter" -> opts.add(WidgetOption.toggle("Combo label", w::labelOn, v -> w.showLabel = v));
            case "reachDisplay" -> opts.add(WidgetOption.toggle("Reach label", w::labelOn, v -> w.showLabel = v));
            case "coordinates" -> {
                opts.add(WidgetOption.toggle("Multi-line", w::multiLineCoordsOn, v -> w.multiLineCoords = v));
                opts.add(WidgetOption.toggle("XYZ label", w::labelOn, v -> w.showLabel = v));
                opts.add(WidgetOption.toggle("Decimals", w::decimalsOn, v -> w.showDecimals = v));
                opts.add(WidgetOption.toggle("Facing", w::axisOn, v -> w.showAxis = v));
            }
            case "waypoints" -> {
                opts.add(WidgetOption.toggle("Coordinates", w::coordinatesOn, v -> w.showCoordinates = v));
                opts.add(WidgetOption.toggle("Distance", w::distanceOn, v -> w.showDistance = v));
            }
            case "timeWeather" -> {
                opts.add(WidgetOption.toggle("Day & weather", w::labelOn, v -> w.showLabel = v));
                opts.add(WidgetOption.toggle("24-hour", w::time24hOn, v -> w.time24h = v));
            }
            case "itemInfo" -> {
                opts.add(WidgetOption.toggle("Item icon", w::itemIconOn, v -> w.showItemIcon = v));
                opts.add(WidgetOption.toggle("Count", w::countOn, v -> w.showCount = v));
                opts.add(WidgetOption.toggle("Durability", w::durabilityOn, v -> w.showDurability = v));
                opts.add(WidgetOption.toggle("Percent", w::percentOn, v -> w.showPercent = v));
            }
            case "clock" -> {
                opts.add(WidgetOption.toggle("Clock label", w::labelOn, v -> w.showLabel = v));
                opts.add(WidgetOption.toggle("Show date", w::dateOn, v -> w.showDate = v));
                opts.add(WidgetOption.toggle("Seconds", w::clockSecondsOn, v -> w.clockSeconds = v));
                opts.add(WidgetOption.toggle("24-hour", w::clock24hOn, v -> w.clock24h = v));
            }
            case "memory" -> {
                opts.add(WidgetOption.toggle("Memory label", w::labelOn, v -> w.showLabel = v));
                opts.add(WidgetOption.toggle("Percent", w::percentOn, v -> w.showPercent = v));
            }
            case "sessionTime" -> opts.add(WidgetOption.toggle("Session label", w::labelOn, v -> w.showLabel = v));
            case "direction" -> {
                opts.add(WidgetOption.toggle("Facing label", w::labelOn, v -> w.showLabel = v));
                opts.add(WidgetOption.toggle("Axis (+X/-Z)", w::axisOn, v -> w.showAxis = v));
                opts.add(WidgetOption.toggle("Yaw angle", w::yawOn, v -> w.showYaw = v));
            }
            case "biome" -> opts.add(WidgetOption.toggle("Biome label", w::labelOn, v -> w.showLabel = v));
            case "saturation" -> {
                opts.add(WidgetOption.toggle("Labels", w::labelOn, v -> w.showLabel = v));
                opts.add(WidgetOption.toggle("Food %", w::percentOn, v -> w.showPercent = v));
            }
            default -> { }
        }
        opts.add(WidgetOption.align(w::alignIndex, w::cycleAlign));
        return opts;
    }

    private int[] toggleRect(int rowIndex, String[] labels, int index) {
        int x = propsX();
        for (int i = 0; i < index; i++) {
            x += 11 + font.width(labels[i]) + 8;
        }
        return new int[]{x, propRowY(rowIndex), 11 + font.width(labels[index]), Math.max(9, propRowH() - 1)};
    }

    private boolean hudEnabledHit(double mx, double my) {
        int[] r = hudEnabledRect();
        return Ui.inRect(mx, my, r[0], r[1], r[2], r[3]);
    }

    // Profiles tab -------------------------------------------------------

    private int profileRowY(int visualIndex) { return bodyY() + 14 + visualIndex * PROFILE_ROW_H; }

    private int[] profileRowRect(int visualIndex) {
        return new int[]{contentX0(), profileRowY(visualIndex), listW(), PROFILE_ROW_H - 1};
    }

    private int visibleProfileRows() {
        return Math.max(1, (bodyBottom() - (bodyY() + 14)) / PROFILE_ROW_H);
    }

    private int profileLabelW() {
        return Math.min(46, Math.max(font.width("Name"), font.width("Server")) + 6);
    }

    /**
     * Profiles details pane rows, top to bottom: title, Name field, Server field,
     * Auto-switch row, action buttons (New / Duplicate / Delete), help text, and the
     * Copy / Paste config row anchored above the footer. All draw + hit tests use these
     * helpers so the rows can never overlap.
     */
    private int profileFieldY(int rowIndex) { return bodyY() + 14 + rowIndex * 18; }

    /** Text field rectangle on Profiles pane row 0 (name) or row 1 (server); shared by draw + hit test. */
    private int[] profileFieldRect(int rowIndex) {
        int fx = propsX() + profileLabelW();
        int fw = Math.max(30, Math.min(propsW() - profileLabelW(), 190));
        return new int[]{fx, profileFieldY(rowIndex), fw, 14};
    }

    private int profilePinY() { return profileFieldY(2) + 2; }
    private int profileActionsY() { return profilePinY() + 16 + 6; }
    private int profileCopyY() { return bodyBottom() - 26; }

    private int[] profileButtonRectAt(int y, int index, int count) {
        int gap = 6;
        int total = Math.min(rowW(), propsW());
        int w = Math.max(24, (total - gap * (count - 1)) / count);
        return new int[]{propsX() + index * (w + gap), y, w, 16};
    }

    /** Buttons on the Profiles pane: row 3 = New / Duplicate / Delete, row 5 = Copy / Paste config. */
    private int[] profileButtonRect(int rowIndex, int index, int count) {
        return profileButtonRectAt(rowIndex >= 5 ? profileCopyY() : profileActionsY(), index, count);
    }

    private int[] profilePinRect() {
        return new int[]{propsX(), profilePinY(), Math.min(propsW(), 190), 16};
    }

    // PvP / Survival tabs ------------------------------------------------

    private int rowW() { return Math.min(contentW(), 280); }
    private int[] optionRow(int index) { return new int[]{contentX0(), bodyY() + index * 18, rowW(), 16}; }
    private int controlRight() { return contentX0() + rowW() - 4; }
    private int smallStepperW() { return 76; }
    private int[] smallStepperRect(int rowIndex) {
        return new int[]{controlRight() - smallStepperW(), bodyY() + rowIndex * 18, smallStepperW(), 16};
    }

    // Crosshair size bar on the PvP tab (row 4). Same track rectangle as the old stepper.
    private static final int PVP_SLIDER_H = 8;
    private int pvpSliderY() { return bodyY() + 4 * 18 + (16 - PVP_SLIDER_H) / 2; }
    private void applyPvpSizeAt(double mx) {
        int[] cs = smallStepperRect(4);
        float progress = Ui.sliderProgress(mx, cs[0], cs[2]);
        working.pvp.crosshairPixelSize = ClientConfig.pixelSizeFromProgress(progress);
    }

    private int pvpSwatchStep() {
        int start = contentX0() + 6 + font.width("Crosshair color") + 8;
        return Ui.swatchStep(controlRight() - start);
    }

    private int pvpSwatchX(int index) {
        return contentX0() + 6 + font.width("Crosshair color") + 8 + index * pvpSwatchStep();
    }

    private int crosshairAreaY() { return bodyY() + 7 * 18 + 6; }
    private int crosshairPreviewW() { return Math.min(110, Math.max(70, rowW() - 90)); }
    private int crosshairPreviewH() { return 36; }
    private boolean crosshairAreaVisible() { return crosshairAreaY() + crosshairPreviewH() < bodyBottom(); }
    private int[] crosshairPreviewRect() {
        return new int[]{contentX0(), crosshairAreaY(), crosshairPreviewW(), crosshairPreviewH()};
    }
    private int[] crosshairEditRect() {
        int[] pv = crosshairPreviewRect();
        int x = pv[0] + pv[2] + 8;
        int w = Math.max(60, Math.min(150, contentX0() + rowW() - x));
        return new int[]{x, pv[1] + (pv[3] - 16) / 2, w, 16};
    }

    private int waypointListY() { return bodyY() + 5 * 18 + 4; }
    private int waypointRowH() { return 12; }
    private int[] addWaypointRect() {
        return new int[]{contentX0() + 6, bodyY() + 4 * 18, Math.min(rowW() - 6, 150), 16};
    }
    private int[] waypointRemoveRect(int index) {
        int rowX = contentX0();
        int rowRight = rowX + rowW();
        return new int[]{rowRight - 13, waypointListY() + index * waypointRowH() + 1, 10, 10};
    }
    private int maxVisibleWaypoints() {
        int count = Math.max(0, working.survival.waypoints.size());
        int available = bodyBottom() - waypointListY();
        int max = available / waypointRowH();
        if (count > max) {
            max -= 1; // leave one row for the "+N more" note
        }
        return Math.max(0, max);
    }

    // Settings tab -------------------------------------------------------

    private int[] keyButtonRect(int rowIndex) {
        int[] r = optionRow(rowIndex);
        int w = 92;
        return new int[]{r[0] + r[2] - 4 - w, r[1], w, r[3]};
    }

    private int[] settingsButtonRect(int rowIndex, int index, int count) {
        int[] r = optionRow(rowIndex);
        int gap = 6;
        int w = Math.min(120, (r[2] - gap * (count - 1)) / count);
        return new int[]{r[0] + index * (w + gap), r[1], w, r[3]};
    }

    // ------------------------------------------------------------------
    // Input
    // ------------------------------------------------------------------

    @Override
    public boolean mouseClicked(MouseButtonEvent event, boolean doubleClick) {
        double mx = event.x();
        double my = event.y();
        if (!event.isLeftMouse()) {
            return true;
        }
        status = null;
        boolean confirmReset = resetConfirm;
        resetConfirm = false;

        int[] done = doneButtonRect();
        if (Ui.inRect(mx, my, done[0], done[1], done[2], done[3])) {
            closeAndSave();
            return true;
        }
        int[] revert = revertButtonRect();
        if (Ui.inRect(mx, my, revert[0], revert[1], revert[2], revert[3])) {
            revert();
            return true;
        }
        int[] editHud = editHudRect();
        if (Ui.inRect(mx, my, editHud[0], editHud[1], editHud[2], editHud[3])) {
            // Corner "Edit HUD" pill: open the mods layout editor directly.
            searchFocused = false;
            profileField = 0;
            listeningKey = 0;
            minecraft.gui.setScreen(new HudEditorScreen(this, false));
            return true;
        }
        int[] editVanilla = editVanillaRect();
        if (Ui.inRect(mx, my, editVanilla[0], editVanilla[1], editVanilla[2], editVanilla[3])) {
            // Corner "Edit Vanilla" pill: open the vanilla layout editor with real previews.
            searchFocused = false;
            profileField = 0;
            listeningKey = 0;
            minecraft.gui.setScreen(new HudEditorScreen(this, true));
            return true;
        }
        for (int i = 0; i < TOP_TABS.length; i++) {
            int[] r = topTabRect(i);
            if (!Ui.inRect(mx, my, r[0], r[1], r[2], r[3])) {
                continue;
            }
            if (TOP_TABS[i] < 0) {
                // Top-bar editor shortcut: -1 = HUD mods editor.
                searchFocused = false;
                profileField = 0;
                listeningKey = 0;
                minecraft.gui.setScreen(new HudEditorScreen(this, false));
                return true;
            }
            if (tab != TOP_TABS[i]) {
                tab = TOP_TABS[i];
                pvpSizeDrag = false;
                searchFocused = false;
                profileField = 0;
                listeningKey = 0;
                vanillaResetConfirm = false;
            }
            return true;
        }
        if (tab == TAB_HUD && hudEnabledHit(mx, my)) {
            working.enabled = !working.enabled;
            return true;
        }
        return switch (tab) {
            case TAB_HUD -> handleHudClick(mx, my);
            case TAB_VANILLA -> handleVanillaClick(mx, my);
            case TAB_PROFILES -> handleProfilesClick(mx, my);
            case TAB_PVP -> handlePvpClick(mx, my);
            case TAB_SURVIVAL -> handleSurvivalClick(mx, my);
            case TAB_SETTINGS -> handleSettingsClick(mx, my, confirmReset);
            default -> true;
        };
    }

    @Override
    public boolean mouseDragged(MouseButtonEvent event, double dragX, double dragY) {
        if (pvpSizeDrag) {
            applyPvpSizeAt(event.x());
            return true;
        }
        return super.mouseDragged(event, dragX, dragY);
    }

    @Override
    public boolean mouseReleased(MouseButtonEvent event) {
        if (pvpSizeDrag) {
            pvpSizeDrag = false;
            return true;
        }
        return super.mouseReleased(event);
    }

    @Override
    public boolean mouseScrolled(double mx, double my, double scrollX, double scrollY) {
        if (scrollY == 0.0) {
            return false;
        }
        int direction = scrollY > 0.0 ? -1 : 1;
        if (tab == TAB_HUD) {
            boolean inListColumn = mx >= col2X() - 2 && mx < col2X() + col2W() + 4
                    && my >= rowsTop() && my < bodyBottom();
            if (inListColumn) {
                scrollList(direction);
                return true;
            }
        } else if (tab == TAB_PROFILES) {
            if (mx >= contentX0() && mx < contentX0() + listW() && my >= bodyY() + 14 && my < bodyBottom()) {
                int maxScroll = Math.max(0, working.profiles.size() - visibleProfileRows());
                profileScroll = Ui.clamp(profileScroll + direction, 0, maxScroll);
                return true;
            }
        }
        return false;
    }

    private void scrollList(int direction) {
        int maxScroll = Math.max(0, filteredWidgets().size() - visibleRows());
        listScroll = Ui.clamp(listScroll + direction, 0, maxScroll);
    }

    // ------------------------------------------------------------------
    // HUD Mods tab
    // ------------------------------------------------------------------

    private boolean handleHudClick(double mx, double my) {
        ClientConfig.HudProfile profile = editingProfile();

        // Search field
        int[] sr = searchRect();
        if (Ui.inRect(mx, my, sr[0], sr[1], sr[2], sr[3])) {
            searchFocused = true;
            return true;
        }
        searchFocused = false;

        // Category list on the left
        for (int i = 0; i < ClientConfig.CATEGORIES.length; i++) {
            int[] r = categoryRowRect(i);
            if (Ui.inRect(mx, my, r[0], r[1], r[2], r[3])) {
                categoryIndex = i;
                listScroll = 0;
                return true;
            }
        }

        // Mod cards: click = select, star = favourite, switch = enable/disable
        List<String> list = filteredWidgets();
        int visible = visibleRows();
        int maxScroll = Math.max(0, list.size() - visible);
        listScroll = Ui.clamp(listScroll, 0, maxScroll);
        for (int i = 0; i < visible && listScroll + i < list.size(); i++) {
            int[] r = listRowRect(i);
            if (!Ui.inRect(mx, my, r[0], r[1], r[2], r[3])) {
                continue;
            }
            String id = list.get(listScroll + i);
            if (ClientConfig.BLOCK_OUTLINES_ID.equals(id)) {
                selectedWidget = id;
                if (Ui.switchHit(mx, my, modSwitchX(r), modSwitchY(r))) {
                    working.pvp.blockOutlines = !working.pvp.blockOutlines;
                }
                return true;
            }
            ClientConfig.HudWidget widget = profile.widget(id);
            if (widget == null) {
                return true;
            }
            if (starHit(mx, my, r)) {
                widget.favorite = !widget.favorite;
                if (categoryIndex == 1) {
                    listScroll = Ui.clamp(listScroll, 0,
                            Math.max(0, filteredWidgets().size() - visibleRows()));
                }
                return true;
            }
            selectedWidget = id;
            if (Ui.switchHit(mx, my, modSwitchX(r), modSwitchY(r)) && !isPlanned(id)) {
                widget.enabled = !widget.enabled;
            }
            return true;
        }

        // Properties pane: Block Outlines edits PvpConfig directly.
        if (ClientConfig.BLOCK_OUTLINES_ID.equals(selectedWidget)) {
            if (working.pvp.blockOutlines && working.enabled) {
                String picked = swatchClicked(mx, my, propRow(PROP_SCALE), "Color");
                if (picked != null) {
                    working.pvp.blockOutlineColor = picked;
                    return true;
                }
                int wsx = propStepperX();
                int wsy = propRowY(propRow(PROP_TEXT_SCALE));
                int wsw = propStepperW();
                int wsh = propStepperH();
                if (stepperHit(mx, my, wsx, wsy, wsw, wsh)) {
                    int dir = stepAt(mx, my, wsx, wsy, wsw, wsh, 1.0f) > 0 ? 1 : -1;
                    working.pvp.blockOutlineWidth = Ui.clamp(working.pvp.blockOutlineWidth + dir,
                            ClientConfig.BLOCK_OUTLINE_MIN_WIDTH, ClientConfig.BLOCK_OUTLINE_MAX_WIDTH);
                }
            }
            return true;
        }
        ClientConfig.HudWidget widget = profile.widget(selectedWidget);
        boolean active = widget != null && widget.enabled && working.enabled && !isPlanned(selectedWidget);
        if (active) {
            int sw = propStepperW();
            int sx = propStepperX();
            int sh = propStepperH();
            int rowScale = propRow(PROP_SCALE);
            int rowText = propRow(PROP_TEXT_SCALE);
            int rowX = propRow(PROP_X);
            int rowY = propRow(PROP_Y);
            int rowBg = propRow(PROP_BG_COLOR);
            int rowOpacity = propRow(PROP_OPACITY);
            int rowBorderCol = propRow(PROP_BORDER_COLOR);
            int rowBorder = propRow(PROP_BORDER);
            int rowRadius = propRow(PROP_RADIUS);
            int rowPadding = propRow(PROP_PADDING);

            // Box scale
            if (stepperHit(mx, my, sx, propRowY(rowScale), sw, sh)) {
                widget.scale = snapScale(widget.scale + stepAt(mx, my, sx, propRowY(rowScale), sw, sh, SCALE_STEP));
                return true;
            }
            // Text scale
            if (stepperHit(mx, my, sx, propRowY(rowText), sw, sh)) {
                widget.textScale = snapRange(
                        widget.textScale + stepAt(mx, my, sx, propRowY(rowText), sw, sh, SCALE_STEP),
                        ClientConfig.TEXT_MIN_SCALE, ClientConfig.TEXT_MAX_SCALE);
                return true;
            }
            // Position X / Y (1 GUI pixel per click)
            if (stepperHit(mx, my, sx, propRowY(rowX), sw, sh)) {
                stepPosition(widget, true, stepAt(mx, my, sx, propRowY(rowX), sw, sh, 1.0f) > 0 ? 1 : -1);
                return true;
            }
            if (stepperHit(mx, my, sx, propRowY(rowY), sw, sh)) {
                stepPosition(widget, false, stepAt(mx, my, sx, propRowY(rowY), sw, sh, 1.0f) > 0 ? 1 : -1);
                return true;
            }
            // Colours
            String picked = swatchClicked(mx, my, propRow(PROP_TEXT_COLOR), LABEL_TEXT_COLOR);
            if (picked != null) {
                widget.textColor = picked;
                return true;
            }
            // Backdrop colour row (picking black makes the card solid black)
            if (rowBg >= 0) {
                picked = swatchClicked(mx, my, rowBg, LABEL_BG_COLOR);
                if (picked != null) {
                    widget.backgroundColor = picked;
                    // Black backdrop means solid black: the default 45% opacity made it look grey.
                    if ("#000000".equals(picked)) {
                        widget.backgroundOpacity = 1.0f;
                    }
                    return true;
                }
            }
            picked = swatchClicked(mx, my, rowBorderCol, LABEL_BORDER_COLOR);
            if (picked != null) {
                widget.borderColor = picked;
                return true;
            }
            // Background opacity
            if (stepperHit(mx, my, sx, propRowY(rowOpacity), sw, sh)) {
                widget.backgroundOpacity = snapOpacity(
                        widget.backgroundOpacity + stepAt(mx, my, sx, propRowY(rowOpacity), sw, sh, OPACITY_STEP));
                return true;
            }
            // Border thickness (0-4 px)
            if (stepperHit(mx, my, sx, propRowY(rowBorder), sw, sh)) {
                widget.borderThickness = Ui.clamp(
                        widget.borderThickness + (stepAt(mx, my, sx, propRowY(rowBorder), sw, sh, 1.0f) > 0 ? 1 : -1),
                        0, ClientConfig.MAX_BORDER);
                return true;
            }
            // Corner radius (0-8 px)
            if (stepperHit(mx, my, sx, propRowY(rowRadius), sw, sh)) {
                widget.cornerRadius = Ui.clamp(
                        widget.cornerRadius + (stepAt(mx, my, sx, propRowY(rowRadius), sw, sh, 1.0f) > 0 ? 1 : -1),
                        0, ClientConfig.MAX_RADIUS);
                return true;
            }
            // Padding (0-12 px)
            if (stepperHit(mx, my, sx, propRowY(rowPadding), sw, sh)) {
                widget.padding = Ui.clamp(
                        widget.padding + (stepAt(mx, my, sx, propRowY(rowPadding), sw, sh, 1.0f) > 0 ? 1 : -1),
                        0, ClientConfig.MAX_PADDING);
                return true;
            }
            // Style toggles: backdrop, shadow, chroma
            String[] styleLabels = STYLE_TOGGLES;
            int styleRow = propRow(PROP_TOGGLES);
            for (int i = 0; i < styleLabels.length; i++) {
                int[] r = toggleRect(styleRow, styleLabels, i);
                if (Ui.inRect(mx, my, r[0], r[1], r[2], r[3])) {
                    switch (styleLabels[i]) {
                        case "Bg" -> widget.showBackground = !widget.backdrop();
                        case "Shadow" -> widget.textShadow = !widget.shadow();
                        default -> widget.chroma = !widget.chroma;
                    }
                    return true;
                }
            }
            // Widget-specific option rows: keystroke colours, alignment, extra switches
            List<WidgetOption> options = widgetOptions(selectedWidget, widget);
            for (int i = 0; i < options.size(); i++) {
                WidgetOption opt = options.get(i);
                int row = widgetOptionRow(i);
                if (opt.kind() == OPT_TOGGLE) {
                    int[] r = toggleRect(row, new String[]{opt.label()}, 0);
                    if (Ui.inRect(mx, my, r[0], r[1], r[2], r[3])) {
                        opt.setter().accept(!opt.getter().getAsBoolean());
                        return true;
                    }
                } else if (opt.kind() == OPT_SWATCH) {
                    String optionPicked = swatchClicked(mx, my, row, opt.label());
                    if (optionPicked != null) {
                        opt.textSetter().accept(optionPicked);
                        return true;
                    }
                } else {
                    int[] r = optionCycleRect(row);
                    if (Ui.inRect(mx, my, r[0], r[1], r[2], r[3])) {
                        opt.textSetter().accept(opt.textGetter().get());
                        return true;
                    }
                }
            }
        }
        return true;
    }

    private static boolean stepperHit(double mx, double my, int x, int y, int w, int h) {
        return Ui.stepperMinusHit(mx, my, x, y, w, h) || Ui.stepperPlusHit(mx, my, x, y, w, h);
    }

    /** Signed step (-step on the minus button, +step on the plus button, 0 elsewhere). */
    private static float stepAt(double mx, double my, int x, int y, int w, int h, float step) {
        if (Ui.stepperMinusHit(mx, my, x, y, w, h)) {
            return -step;
        }
        if (Ui.stepperPlusHit(mx, my, x, y, w, h)) {
            return step;
        }
        return 0.0f;
    }

    /** Moves a widget by {@code delta} GUI pixels, keeping it fully on screen. */
    private void stepPosition(ClientConfig.HudWidget widget, boolean horizontal, int delta) {
        if (minecraft == null) {
            return;
        }
        int[] b = HudRenderer.widgetBounds(minecraft, working, selectedWidget, widget);
        if (horizontal) {
            int max = Math.max(0, width - b[2]);
            widget.x = Math.max(0, Math.min(max, Math.round(widget.x) + delta));
        } else {
            int max = Math.max(0, height - b[3]);
            widget.y = Math.max(0, Math.min(max, Math.round(widget.y) + delta));
        }
    }

    // ------------------------------------------------------------------
    // Vanilla HUD tab
    // ------------------------------------------------------------------

    private boolean handleVanillaClick(double mx, double my) {
        ClientConfig.HudProfile profile = editingProfile();
        int[] resetAll = vanillaResetRect();
        boolean onResetAll = Ui.inRect(mx, my, resetAll[0], resetAll[1], resetAll[2], resetAll[3]);
        if (!onResetAll) {
            vanillaResetConfirm = false;
        }
        for (int i = 0; i < ClientConfig.VANILLA_IDS.size(); i++) {
            int[] r = vanillaRowRect(i);
            if (!Ui.inRect(mx, my, r[0], r[1], r[2], r[3])) {
                continue;
            }
            String id = ClientConfig.VANILLA_IDS.get(i);
            selectedVanilla = id;
            ClientConfig.VanillaElement el = profile.element(id);
            if (Ui.switchHit(mx, my, vanillaSwitchX(r), vanillaSwitchY(r)) && el != null
                    && !ClientConfig.isPlannedVanilla(id)) {
                el.hidden = !el.hidden;
            }
            return true;
        }

        if (onResetAll) {
            if (vanillaResetConfirm) {
                resetAllVanilla(profile);
                vanillaResetConfirm = false;
                status = "Vanilla HUD reset to defaults";
                statusColor = Ui.MUTED;
            } else {
                vanillaResetConfirm = true;
                status = "Click again to reset all vanilla HUD elements";
                statusColor = Ui.AMBER;
            }
            return true;
        }

        String id = selectedVanilla;
        ClientConfig.VanillaElement el = profile.element(id);
        boolean planned = ClientConfig.isPlannedVanilla(id);
        if (el != null && !planned && working.enabled) {
            // Shown checkbox
            int[] shown = toggleRect(VPROP_SHOWN, new String[]{"Shown"}, 0);
            if (Ui.inRect(mx, my, shown[0], shown[1], shown[2], shown[3])) {
                el.hidden = !el.hidden;
                return true;
            }
            int sw = propStepperW();
            int sx = propStepperX();
            int sh = propStepperH();
            boolean active = !el.hidden;
            if (active) {
                if (stepperHit(mx, my, sx, propRowY(VPROP_SCALE), sw, sh)) {
                    el.scale = snapRange(el.scale + stepAt(mx, my, sx, propRowY(VPROP_SCALE), sw, sh, SCALE_STEP),
                            ClientConfig.ELEMENT_MIN_SCALE, ClientConfig.ELEMENT_MAX_SCALE);
                    return true;
                }
                if (stepperHit(mx, my, sx, propRowY(VPROP_X), sw, sh)) {
                    el.offsetX = Math.round(el.offsetX + stepAt(mx, my, sx, propRowY(VPROP_X), sw, sh, 1.0f));
                    return true;
                }
                if (stepperHit(mx, my, sx, propRowY(VPROP_Y), sw, sh)) {
                    el.offsetY = Math.round(el.offsetY + stepAt(mx, my, sx, propRowY(VPROP_Y), sw, sh, 1.0f));
                    return true;
                }
                int[] reset = resetElementRect();
                if (Ui.inRect(mx, my, reset[0], reset[1], reset[2], reset[3])) {
                    el.offsetX = 0.0f;
                    el.offsetY = 0.0f;
                    el.scale = 1.0f;
                    status = vanillaLabel(id) + " reset to its default position";
                    statusColor = Ui.MUTED;
                    return true;
                }
            }
        }
        return true;
    }

    private int[] resetElementRect() {
        int w = Math.min(propsW(), 96);
        return new int[]{propsX(), propRowY(VPROP_Y) + propRowH() + 3, w, 15};
    }

    /** "Reset vanilla HUD": resets every vanilla element of the editing profile (never HUD mods). */
    private int[] vanillaResetRect() {
        int[] reset = resetElementRect();
        int w = Math.min(propsW(), 140);
        return new int[]{propsX(), reset[1] + reset[3] + 4, w, 15};
    }

    private static void resetAllVanilla(ClientConfig.HudProfile profile) {
        if (profile == null) {
            return;
        }
        for (String id : ClientConfig.VANILLA_IDS) {
            ClientConfig.VanillaElement el = profile.element(id);
            if (el == null) {
                continue;
            }
            el.hidden = false;
            el.offsetX = 0.0f;
            el.offsetY = 0.0f;
            el.scale = 1.0f;
        }
    }

    // ------------------------------------------------------------------
    // Profiles tab
    // ------------------------------------------------------------------

    private boolean handleProfilesClick(double mx, double my) {
        // Text fields first (so clicks inside the focused field keep it focused)
        int[] nameField = profileFieldRect(0);
        if (Ui.inRect(mx, my, nameField[0], nameField[1], nameField[2], nameField[3])) {
            profileField = 1;
            searchFocused = false;
            return true;
        }
        int[] serverField = profileFieldRect(1);
        if (Ui.inRect(mx, my, serverField[0], serverField[1], serverField[2], serverField[3])) {
            profileField = 2;
            searchFocused = false;
            return true;
        }
        profileField = 0;

        // Profile list
        int visible = visibleProfileRows();
        int total = working.profiles.size();
        int maxScroll = Math.max(0, total - visible);
        profileScroll = Ui.clamp(profileScroll, 0, maxScroll);
        for (int i = 0; i < visible && profileScroll + i < total; i++) {
            int[] r = profileRowRect(i);
            if (Ui.inRect(mx, my, r[0], r[1], r[2], r[3])) {
                profileIndex = profileScroll + i;
                return true;
            }
        }

        // Auto-switch toggle (row 2)
        int[] pin = profilePinRect();
        if (Ui.inRect(mx, my, pin[0], pin[1], pin[2], pin[3])) {
            if (working.activeProfile == null || working.activeProfile.isEmpty()) {
                ClientConfig.HudProfile profile = editingProfile();
                working.activeProfile = profile.id == null ? "" : profile.id;
                status = "Pinned \"" + profile.name + "\" - the HUD uses it everywhere";
                statusColor = Ui.GREEN;
            } else {
                working.activeProfile = "";
                status = "Automatic switching restored (by server address)";
                statusColor = Ui.GREEN;
            }
            return true;
        }

        // New / Duplicate / Delete (row 3)
        int[] add = profileButtonRect(3, 0, 3);
        if (Ui.inRect(mx, my, add[0], add[1], add[2], add[3])) {
            addProfile(false);
            return true;
        }
        int[] dup = profileButtonRect(3, 1, 3);
        if (Ui.inRect(mx, my, dup[0], dup[1], dup[2], dup[3])) {
            addProfile(true);
            return true;
        }
        int[] del = profileButtonRect(3, 2, 3);
        if (Ui.inRect(mx, my, del[0], del[1], del[2], del[3])) {
            deleteProfile();
            return true;
        }

        // Copy / Paste config (row 5)
        int[] copy = profileButtonRect(5, 0, 2);
        if (Ui.inRect(mx, my, copy[0], copy[1], copy[2], copy[3])) {
            copyConfig();
            return true;
        }
        int[] paste = profileButtonRect(5, 1, 2);
        if (Ui.inRect(mx, my, paste[0], paste[1], paste[2], paste[3])) {
            pasteConfig();
            return true;
        }
        return true;
    }

    private void addProfile(boolean duplicate) {
        ClientConfig.HudProfile source = editingProfile();
        ClientConfig.HudProfile created = duplicate ? source.copy() : new ClientConfig.HudProfile();
        if (!duplicate) {
            // A new profile starts from the currently selected layout, so common modules are
            // already in place; only its identity differs.
            ClientConfig.HudProfile template = source.copy();
            created.widgets = template.widgets;
            created.vanilla = template.vanilla;
        }
        created.id = working.nextProfileId();
        String baseName = duplicate ? source.name + " copy" : "Profile " + (working.profiles.size() + 1);
        if (baseName.length() > 28) {
            baseName = baseName.substring(0, 28);
        }
        String name = baseName;
        int suffix = 2;
        while (nameTaken(name)) {
            String tail = " " + suffix++;
            String trimmed = baseName.length() + tail.length() > 28
                    ? baseName.substring(0, 28 - tail.length()) : baseName;
            name = trimmed + tail;
        }
        created.name = name;
        created.server = "";
        working.profiles.add(created);
        profileIndex = working.profiles.size() - 1;
        profileScroll = Ui.clamp(profileScroll, 0, Math.max(0, working.profiles.size() - visibleProfileRows()));
        ensureProfileVisible();
        status = (duplicate ? "Duplicated as \"" : "Created \"") + name + "\"";
        statusColor = Ui.GREEN;
    }

    private boolean nameTaken(String name) {
        for (ClientConfig.HudProfile profile : working.profiles) {
            if (profile != null && profile.name != null && profile.name.equalsIgnoreCase(name)) {
                return true;
            }
        }
        return false;
    }

    private void ensureProfileVisible() {
        int visible = visibleProfileRows();
        if (profileIndex < profileScroll) {
            profileScroll = profileIndex;
        } else if (profileIndex >= profileScroll + visible) {
            profileScroll = profileIndex - visible + 1;
        }
        profileScroll = Ui.clamp(profileScroll, 0, Math.max(0, working.profiles.size() - visible));
    }

    private void deleteProfile() {
        if (profileIndex <= 0) {
            status = "The default profile cannot be deleted";
            statusColor = Ui.AMBER;
            return;
        }
        if (working.profiles.size() <= 1) {
            return;
        }
        ClientConfig.HudProfile removed = working.profiles.remove(profileIndex);
        if (removed != null && removed.id != null && removed.id.equals(working.activeProfile)) {
            working.activeProfile = "";
        }
        profileIndex = Math.max(0, profileIndex - 1);
        ensureProfileVisible();
        status = "Deleted \"" + (removed == null ? "Profile" : removed.name) + "\"";
        statusColor = Ui.MUTED;
    }

    private void copyConfig() {
        if (minecraft == null || minecraft.keyboardHandler == null) {
            return;
        }
        try {
            minecraft.keyboardHandler.setClipboard(working.toJson());
            status = "Config JSON copied to the clipboard";
            statusColor = Ui.GREEN;
        } catch (RuntimeException e) {
            status = "Could not access the clipboard";
            statusColor = Ui.RED;
        }
    }

    private void pasteConfig() {
        if (minecraft == null || minecraft.keyboardHandler == null) {
            return;
        }
        String clip;
        try {
            clip = minecraft.keyboardHandler.getClipboard();
        } catch (RuntimeException e) {
            status = "Could not access the clipboard";
            statusColor = Ui.RED;
            return;
        }
        ClientConfig parsed = ClientConfig.fromJson(clip);
        if (parsed == null) {
            status = "Clipboard does not contain an Aetheris config";
            statusColor = Ui.RED;
            return;
        }
        working = parsed;
        profileIndex = indexOfProfile(working.profileForCurrentServer());
        profileScroll = 0;
        profileField = 0;
        listScroll = 0;
        ensureProfileVisible();
        status = "Config pasted - press Done to apply and save";
        statusColor = Ui.GREEN;
    }

    // ------------------------------------------------------------------
    // PvP tab
    // ------------------------------------------------------------------

    private boolean handlePvpClick(double mx, double my) {
        ClientConfig.PvpConfig pvp = working.pvp;
        int[] r0 = optionRow(0);
        if (Ui.inRect(mx, my, r0[0], r0[1], r0[2], r0[3])) { pvp.toggleSprint = !pvp.toggleSprint; return true; }
        int[] r1 = optionRow(1);
        if (Ui.inRect(mx, my, r1[0], r1[1], r1[2], r1[3])) { pvp.toggleSneak = !pvp.toggleSneak; return true; }
        int[] r2 = optionRow(2);
        if (Ui.inRect(mx, my, r2[0], r2[1], r2[2], r2[3])) { pvp.customCrosshair = !pvp.customCrosshair; return true; }

        // Crosshair colour swatches
        int step = pvpSwatchStep();
        int size = Ui.swatchSize(step);
        int swatchY = optionRow(3)[1] + (16 - size) / 2;
        for (int i = 0; i < Ui.COLOR_PRESETS.length; i++) {
            int sx = pvpSwatchX(i);
            if (step > 0 && Ui.inRect(mx, my, sx, swatchY, size, size)) {
                pvp.crosshairColor = Ui.COLOR_PRESETS[i];
                return true;
            }
        }
        // Crosshair size bar: click or drag along the track to scale the crosshair.
        int[] cs = smallStepperRect(4);
        if (Ui.sliderHit(mx, my, cs[0], pvpSliderY(), cs[2], PVP_SLIDER_H)) {
            pvpSizeDrag = true;
            applyPvpSizeAt(mx);
            return true;
        }
        // Invert color row (only while the custom crosshair is on, matching its dimmed row)
        int[] r5 = optionRow(5);
        if (Ui.inRect(mx, my, r5[0], r5[1], r5[2], r5[3])) {
            if (pvp.customCrosshair) {
                pvp.crosshairInvert = !pvp.crosshairInvert;
            }
            return true;
        }
        // Open the custom crosshair designer (button next to the preview, or the preview itself)
        if (crosshairAreaVisible()) {
            int[] pv = crosshairPreviewRect();
            if (Ui.inRect(mx, my, pv[0], pv[1], pv[2], pv[3])) {
                minecraft.gui.setScreen(new CrosshairEditorScreen(this));
                return true;
            }
            int[] ce = crosshairEditRect();
            if (Ui.inRect(mx, my, ce[0], ce[1], ce[2], ce[3])) {
                minecraft.gui.setScreen(new CrosshairEditorScreen(this));
                return true;
            }
        }
        return true;
    }

    // ------------------------------------------------------------------
    // Survival tab
    // ------------------------------------------------------------------

    private boolean handleSurvivalClick(double mx, double my) {
        ClientConfig.SurvivalConfig survival = working.survival;
        int[] r0 = optionRow(0);
        if (Ui.inRect(mx, my, r0[0], r0[1], r0[2], r0[3])) { survival.zoomEnabled = !survival.zoomEnabled; return true; }

        int[] zf = smallStepperRect(1);
        if (Ui.stepperMinusHit(mx, my, zf[0], zf[1], zf[2], zf[3])) {
            survival.zoomFovMultiplier = snap(survival.zoomFovMultiplier - 0.05f, 0.10f, 1.00f);
            return true;
        }
        if (Ui.stepperPlusHit(mx, my, zf[0], zf[1], zf[2], zf[3])) {
            survival.zoomFovMultiplier = snap(survival.zoomFovMultiplier + 0.05f, 0.10f, 1.00f);
            return true;
        }

        int[] r2 = optionRow(2);
        if (Ui.inRect(mx, my, r2[0], r2[1], r2[2], r2[3])) { survival.fullbright = !survival.fullbright; return true; }
        int[] r3 = optionRow(3);
        if (Ui.inRect(mx, my, r3[0], r3[1], r3[2], r3[3])) { survival.waypointsEnabled = !survival.waypointsEnabled; return true; }

        int[] add = addWaypointRect();
        if (Ui.inRect(mx, my, add[0], add[1], add[2], add[3])) {
            addWaypointHere();
            return true;
        }

        int visible = Math.min(working.survival.waypoints.size(), maxVisibleWaypoints());
        for (int i = 0; i < visible; i++) {
            int[] rm = waypointRemoveRect(i);
            if (Ui.inRect(mx, my, rm[0], rm[1], rm[2], rm[3])) {
                working.survival.waypoints.remove(i);
                status = "Waypoint removed";
                statusColor = Ui.MUTED;
                return true;
            }
        }
        return true;
    }

    private void addWaypointHere() {
        LocalPlayer player = minecraft == null ? null : minecraft.player;
        if (player == null || working.survival.waypoints.size() >= 64) {
            status = "Cannot add a waypoint here";
            statusColor = Ui.RED;
            return;
        }
        String name = "Waypoint";
        for (int n = working.survival.waypoints.size() + 1; n < 1000; n++) {
            String candidate = "Waypoint " + n;
            boolean used = false;
            for (ClientConfig.Waypoint wp : working.survival.waypoints) {
                if (wp != null && candidate.equalsIgnoreCase(wp.name)) {
                    used = true;
                    break;
                }
            }
            if (!used) {
                name = candidate;
                break;
            }
        }
        ClientConfig.Waypoint wp = new ClientConfig.Waypoint();
        wp.name = name;
        wp.x = Math.round(player.getX());
        wp.y = Math.round(player.getY());
        wp.z = Math.round(player.getZ());
        working.survival.waypoints.add(wp);
        status = "Added " + name + " at your position";
        statusColor = Ui.GREEN;
    }

    // ------------------------------------------------------------------
    // Settings tab
    // ------------------------------------------------------------------

    private boolean handleSettingsClick(double mx, double my, boolean confirmReset) {
        // Keybind rows 0-2
        for (int row = 0; row < 3; row++) {
            int[] kb = keyButtonRect(row);
            if (Ui.inRect(mx, my, kb[0], kb[1], kb[2], kb[3])) {
                listeningKey = row + 1;
                status = "Press a key... (Esc cancels)";
                statusColor = Ui.ACCENT_HOVER;
                return true;
            }
        }
        // Copy / Paste config (row 4)
        int[] copy = settingsButtonRect(4, 0, 2);
        if (Ui.inRect(mx, my, copy[0], copy[1], copy[2], copy[3])) {
            copyConfig();
            return true;
        }
        int[] paste = settingsButtonRect(4, 1, 2);
        if (Ui.inRect(mx, my, paste[0], paste[1], paste[2], paste[3])) {
            pasteConfig();
            return true;
        }
        // Reset everything (row 5) - needs a second click to confirm
        int[] reset = settingsButtonRect(5, 0, 1);
        if (Ui.inRect(mx, my, reset[0], reset[1], reset[2], reset[3])) {
            if (!confirmReset) {
                resetConfirm = true;
                status = "Click Reset again to restore all defaults (Revert still discards this)";
                statusColor = Ui.AMBER;
            } else {
                boolean wasEnabled = true;
                working = new ClientConfig();
                working.ensureDefaults();
                working.enabled = wasEnabled;
                profileIndex = 0;
                profileScroll = 0;
                profileField = 0;
                searchQuery = "";
                listScroll = 0;
                categoryIndex = 0;
                status = "All settings reset to defaults - press Done to save";
                statusColor = Ui.GREEN;
            }
            return true;
        }
        return true;
    }

    // ------------------------------------------------------------------
    // Rendering
    // ------------------------------------------------------------------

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
        // Screen.extractRenderStateWithTooltipAndSubtitles draws the background first (blur
        // skipped, see extractBlurredBackground); lay our dark veil on top.
        Ui.fill(ex, 0, 0, width, height, 0xA610141C);

        int mx = ex.mouseX();
        int my = ex.mouseY();

        int px0 = panelX0();
        int py0 = panelY0();
        int px1 = panelX1();
        int py1 = panelY1();
        // Floating rounded panel with a soft drop shadow.
        Ui.roundedFrame(ex, px0, py0 + 3, px1 - px0, py1 - py0, 9, 0x66000000, 0, 0);
        Ui.roundedFrame(ex, px0, py0, px1 - px0, py1 - py0, 9, Ui.PANEL_BG, Ui.BORDER, 1);
        renderTopBar(ex, mx, my);

        switch (tab) {
            case TAB_HUD -> renderHudTab(ex, mx, my);
            case TAB_VANILLA -> renderVanillaTab(ex, mx, my);
            case TAB_PROFILES -> renderProfilesTab(ex, mx, my);
            case TAB_PVP -> renderPvpTab(ex, mx, my);
            case TAB_SURVIVAL -> renderSurvivalTab(ex, mx, my);
            case TAB_SETTINGS -> renderSettingsTab(ex, mx, my);
            default -> { }
        }
        renderFooter(ex, mx, my);
    }

    private void renderTopBar(GuiGraphicsExtractor ex, int mx, int my) {
        int px0 = panelX0();
        int py0 = panelY0();
        int px1 = panelX1();
        int tb = topBarH();
        // Header band: rounded along the panel's top edge, squared off at the bottom.
        Ui.roundedFrame(ex, px0 + 1, py0 + 1, px1 - px0 - 2, tb, 8, Ui.PANEL_HEADER, 0, 0);
        Ui.fill(ex, px0 + 1, py0 + tb - 8, px1 - 1, py0 + tb, Ui.PANEL_HEADER);
        Ui.fill(ex, px0 + 1, py0 + tb, px1 - 1, py0 + tb + 1, Ui.BORDER_SOFT);

        // Logo tile + AETHERIS CLIENT wordmark
        int x0 = contentX0();
        int ly = py0 + 6;
        Ui.roundedFrame(ex, x0, ly, 16, 16, 5, Ui.ACCENT, 0, 0);
        HudIcons.draw(ex, HudIcons.LOGO_ID, x0, ly, 16.0f, Ui.ON_ACCENT);
        int tx = x0 + 21;
        Ui.textShadow(ex, font, BRAND_NAME, tx, ly + 4, Ui.TEXT);
        Ui.text(ex, font, BRAND_SUFFIX, tx + font.width(BRAND_NAME) + 4, ly + 4, Ui.ACCENT_HOVER);

        // Pill tabs: the active tab is a solid accent pill with white text.
        String[] labels = topTabLabels();
        for (int i = 0; i < TOP_TABS.length; i++) {
            int[] r = topTabRect(i);
            boolean selected = TOP_TABS[i] == tab;
            boolean hover = Ui.inRect(mx, my, r[0], r[1], r[2], r[3]);
            if (selected) {
                Ui.roundedFrame(ex, r[0], r[1], r[2], r[3], 8, Ui.ACCENT, 0, 0);
            } else if (hover) {
                Ui.roundedFrame(ex, r[0], r[1], r[2], r[3], 8, Ui.ROW_HOVER, 0, 0);
            }
            Ui.textCentered(ex, font, labels[i], r[0] + r[2] / 2, r[1] + 4,
                    selected ? Ui.ON_ACCENT : (hover ? Ui.TEXT : Ui.TEXT_DIM));
        }

        // Corner editor pills: both layout editors live here now, not in the tab row.
        drawCornerPill(ex, editHudRect(), EDIT_HUD_LABEL, mx, my);
        drawCornerPill(ex, editVanillaRect(), EDIT_VANILLA_LABEL, mx, my);
    }

    /** Accent pill in the top-right corner of the header (used by Edit HUD and Edit Vanilla). */
    private void drawCornerPill(GuiGraphicsExtractor ex, int[] r, String label, int mx, int my) {
        boolean hover = Ui.inRect(mx, my, r[0], r[1], r[2], r[3]);
        Ui.roundedFrame(ex, r[0], r[1], r[2], r[3], 8, hover ? Ui.ACCENT_HOVER : Ui.ACCENT, 0, 0);
        Ui.textCentered(ex, font, label, r[0] + r[2] / 2, r[1] + 4, Ui.ON_ACCENT);
    }

    // HUD Mods tab -------------------------------------------------------

    private void drawTextField(GuiGraphicsExtractor ex, int[] rect, String value, String placeholder,
                               boolean focused, int mx, int my) {
        boolean hover = Ui.inRect(mx, my, rect[0], rect[1], rect[2], rect[3]);
        Ui.roundedFrame(ex, rect[0], rect[1], rect[2], rect[3], 4,
                hover ? Ui.FIELD_HOVER : Ui.FIELD_BG, focused ? Ui.ACCENT : (hover ? Ui.BORDER : Ui.BORDER_SOFT), 1);
        String shown;
        int color;
        if (value == null || value.isEmpty()) {
            shown = focused ? "|" : (placeholder == null ? "" : placeholder);
            color = focused ? Ui.TEXT : Ui.MUTED;
        } else {
            shown = focused ? value + "|" : value;
            color = Ui.TEXT;
        }
        int maxText = rect[2] - 8;
        // Keep the tail visible while typing so the caret stays in view.
        if (font.width(shown) > maxText) {
            int start = 0;
            while (start < shown.length() - 1 && font.width(shown.substring(start)) > maxText) {
                start++;
            }
            shown = shown.substring(start);
        }
        Ui.text(ex, font, shown, rect[0] + 4, rect[1] + (rect[3] - 9) / 2 + 1, color);
    }

    private void renderHudTab(GuiGraphicsExtractor ex, int mx, int my) {
        ClientConfig.HudProfile profile = editingProfile();

        // ---- Left column: search field, category pills, profile tag, HUD master switch ----
        drawTextField(ex, searchRect(), searchQuery, "Search mods...", searchFocused, mx, my);
        for (int i = 0; i < ClientConfig.CATEGORIES.length; i++) {
            int[] r = categoryRowRect(i);
            boolean selected = i == categoryIndex;
            boolean hover = Ui.inRect(mx, my, r[0], r[1], r[2], r[3]);
            if (selected) {
                Ui.roundedFrame(ex, r[0], r[1], r[2], r[3], Math.min(5, r[3] / 2), Ui.ACCENT, 0, 0);
            } else if (hover) {
                Ui.roundedFrame(ex, r[0], r[1], r[2], r[3], Math.min(5, r[3] / 2), Ui.ROW_HOVER, 0, 0);
            }
            int labelColor = selected ? Ui.ON_ACCENT : (hover ? Ui.TEXT : Ui.TEXT_DIM);
            Ui.text(ex, font, Ui.fit(font, ClientConfig.CATEGORIES[i], r[2] - 8), r[0] + 4,
                    r[1] + (r[3] - 9) / 2 + 1, labelColor);
        }

        String profileName = profile.name == null ? "Profile" : profile.name;
        Ui.text(ex, font, Ui.fit(font, "Profile: " + profileName, col1W()), contentX0(), profileTagY(), Ui.MUTED);

        int[] he = hudEnabledRect();
        boolean heHover = hudEnabledHit(mx, my);
        Ui.roundedFrame(ex, he[0], he[1], he[2], he[3], 5,
                heHover ? Ui.ROW_HOVER : Ui.ROW_BG, working.enabled ? Ui.ACCENT_DIM : Ui.BORDER_SOFT, 1);
        Ui.text(ex, font, Ui.fit(font, "HUD enabled", he[2] - 28), he[0] + 6, he[1] + (he[3] - 9) / 2 + 1,
                working.enabled ? Ui.TEXT : Ui.AMBER);
        Ui.drawSwitch(ex, he[0] + he[2] - 6 - Ui.SWITCH_W, he[1] + (he[3] - Ui.SWITCH_H) / 2,
                working.enabled, true, heHover);

        // ---- Middle column: mod cards with icon tile, description, star and switch ----
        List<String> list = filteredWidgets();
        int visible = visibleRows();
        int maxScroll = Math.max(0, list.size() - visible);
        listScroll = Ui.clamp(listScroll, 0, maxScroll);
        for (int i = 0; i < visible && listScroll + i < list.size(); i++) {
            String id = list.get(listScroll + i);
            // Block Outlines is a PvpConfig-backed card, not a HUD widget, so it has no HudWidget.
            boolean blockOutlines = ClientConfig.BLOCK_OUTLINES_ID.equals(id);
            ClientConfig.HudWidget widget = blockOutlines ? null : profile.widget(id);
            if (!blockOutlines && widget == null) {
                continue;
            }
            boolean enabled = blockOutlines ? working.pvp.blockOutlines : widget.enabled;
            int[] r = listRowRect(i);
            boolean selected = id.equals(selectedWidget);
            boolean planned = isPlanned(id);
            boolean hover = Ui.inRect(mx, my, r[0], r[1], r[2], r[3]);
            // Selection is an outline only: the card keeps its normal fill.
            int bg;
            if (planned) {
                bg = hover && !selected ? 0xFF1C2438 : 0xFF141A28;
            } else {
                bg = hover && !selected ? Ui.ROW_HOVER : Ui.ROW_BG;
            }
            Ui.roundedFrame(ex, r[0], r[1], r[2], r[3], 5, bg,
                    selected ? Ui.ACCENT : (hover ? Ui.BORDER : Ui.BORDER_SOFT), 1);

            // Icon tile: pixel-art sprite for the mod, accent-filled when the mod is on.
            int tile = 14;
            int tileX = r[0] + 6;
            int tileY = r[1] + (r[3] - tile) / 2;
            int tileBg = planned ? 0xFF232A3C : (enabled ? Ui.ACCENT : 0xFF242D42);
            Ui.roundedFrame(ex, tileX, tileY, tile, tile, 4, tileBg, 0, 0);
            int iconColor = planned ? Ui.MUTED : (enabled ? Ui.ON_ACCENT : Ui.TEXT_DIM);
            float iconSize = 10.0f;
            HudIcons.draw(ex, id, tileX + (tile - iconSize) / 2.0f, tileY + (tile - iconSize) / 2.0f,
                    iconSize, iconColor);

            int swX = modSwitchX(r);
            int swY = modSwitchY(r);
            int textX = tileX + tile + 6;
            // Favourites only exist for real HUD widgets, so the card needs no star gutter.
            int textW = swX - (blockOutlines ? 6 : 16) - textX;
            String label = widgetLabel(id) + (planned ? " (soon)" : "");
            int labelColor = planned ? Ui.MUTED : (enabled ? Ui.TEXT : Ui.TEXT_DIM);
            if (r[3] >= 24) {
                int ty = r[1] + (r[3] - 18) / 2;
                Ui.text(ex, font, Ui.fit(font, label, textW), textX, ty, labelColor);
                Ui.text(ex, font, Ui.fit(font, widgetDescription(id), textW), textX, ty + 10, Ui.MUTED);
            } else {
                Ui.text(ex, font, Ui.fit(font, label, textW), textX, r[1] + (r[3] - 9) / 2 + 1, labelColor);
            }

            if (!blockOutlines) {
                boolean starHover = starHit(mx, my, r);
                float starSize = 8.0f;
                int starColor = widget.favorite ? Ui.AMBER : (starHover ? Ui.TEXT : Ui.MUTED);
                HudIcons.draw(ex, "__star", swX - 8 - starSize / 2.0f, r[1] + (r[3] - starSize) / 2.0f,
                        starSize, starColor);
            }
            Ui.drawSwitch(ex, swX, swY, enabled && !planned, !planned,
                    Ui.switchHit(mx, my, swX, swY));
        }
        if (list.isEmpty()) {
            Ui.text(ex, font, Ui.fit(font, "No mods match.", col2W() - 4), col2X() + 2, rowsTop() + 2, Ui.MUTED);
        }
        // Scrollbar
        if (list.size() > visible) {
            int[] bar = scrollbarRect();
            Ui.fill(ex, bar[0], bar[1], bar[0] + bar[2], bar[1] + bar[3], 0x33FFFFFF);
            int thumbH = Math.max(8, Math.round(bar[3] * (float) visible / list.size()));
            int thumbY = bar[1] + Math.round((bar[3] - thumbH) * (maxScroll == 0 ? 0.0f : (float) listScroll / maxScroll));
            Ui.fill(ex, bar[0], thumbY, bar[0] + bar[2], thumbY + thumbH, Ui.ACCENT);
        }

        // ---- Right column: live preview + widget settings ----
        renderWidgetProperties(ex, mx, my, profileName);
    }

    private void renderWidgetProperties(GuiGraphicsExtractor ex, int mx, int my, String profileName) {
        int x = propsX();
        int w = propsW();

        if (ClientConfig.BLOCK_OUTLINES_ID.equals(selectedWidget)) {
            renderBlockOutlineProperties(ex, mx, my);
            return;
        }

        ClientConfig.HudWidget widget = editingProfile().widget(selectedWidget);
        if (widget == null) {
            return;
        }
        String label = widgetLabel(selectedWidget);
        Ui.textShadow(ex, font, label, x, propTopY(), Ui.TEXT);

        String pill;
        int pillColor;
        if (isPlanned(selectedWidget)) {
            pill = "PLANNED";
            pillColor = Ui.AMBER;
        } else if (widget.enabled) {
            pill = "ON";
            pillColor = Ui.GREEN;
        } else {
            pill = "OFF";
            pillColor = Ui.MUTED;
        }
        int pillW = font.width(pill);
        if (w > font.width(label) + pillW + 10) {
            Ui.text(ex, font, pill, x + w - pillW, propTopY() + 1, pillColor);
        }

        // Live preview of the selected mod with its current style, plus a one-line description.
        if (propPreviewH() > 0) {
            renderWidgetPreview(ex, x, propTopY() + 12, w, propPreviewH());
            Ui.text(ex, font, Ui.fit(font, widgetDescription(selectedWidget), w), x,
                    propTopY() + 12 + propPreviewH() + 3, Ui.MUTED);
        }

        if (isPlanned(selectedWidget)) {
            int y = propRowY(PROP_SCALE);
            Ui.text(ex, font, "Not drawn in game yet.", x, y, Ui.MUTED);
            if (propRowH() > 11) {
                Ui.text(ex, font, "Kept for a future update.", x, y + 11, Ui.MUTED);
            }
        } else {
            boolean active = widget.enabled && working.enabled;
            int labelColor = active ? Ui.TEXT_DIM : Ui.MUTED;
            int sw = propStepperW();
            int sx = propStepperX();
            int sh = propStepperH();

            int rowScale = propRow(PROP_SCALE);
            int rowText = propRow(PROP_TEXT_SCALE);
            int rowX = propRow(PROP_X);
            int rowY = propRow(PROP_Y);
            int rowBg = propRow(PROP_BG_COLOR);
            int rowOpacity = propRow(PROP_OPACITY);
            int rowBorderCol = propRow(PROP_BORDER_COLOR);
            int rowBorder = propRow(PROP_BORDER);
            int rowRadius = propRow(PROP_RADIUS);
            int rowPadding = propRow(PROP_PADDING);
            int rowStyle = propRow(PROP_TOGGLES);

            // 0: Box scale
            Ui.text(ex, font, "Scale", x, propTextY(rowScale), labelColor);
            Ui.drawStepper(ex, font, sx, propRowY(rowScale), sw, sh,
                    String.format(Locale.ROOT, "%.2fx", widget.scale), mx, my, active);

            // 1: Text scale
            Ui.text(ex, font, "Text", x, propTextY(rowText), labelColor);
            Ui.drawStepper(ex, font, sx, propRowY(rowText), sw, sh,
                    String.format(Locale.ROOT, "%.2fx", HudRenderer.textScaleOf(widget)), mx, my, active);

            // 2-3: Position (X / Y in GUI pixels)
            Ui.text(ex, font, "Place X", x, propTextY(rowX), labelColor);
            Ui.drawStepper(ex, font, sx, propRowY(rowX), sw, sh,
                    String.valueOf(Math.round(widget.x)), mx, my, active);
            Ui.text(ex, font, "Place Y", x, propTextY(rowY), labelColor);
            Ui.drawStepper(ex, font, sx, propRowY(rowY), sw, sh,
                    String.valueOf(Math.round(widget.y)), mx, my, active);

            // 4-5: Text colour + backdrop colour
            drawSwatchRow(ex, propRow(PROP_TEXT_COLOR), LABEL_TEXT_COLOR, widget.textColor, active, mx, my);
            drawSwatchRow(ex, rowBg, LABEL_BG_COLOR, widget.backgroundColor, active, mx, my);

            // 6: Background opacity
            Ui.text(ex, font, "Opacity", x, propTextY(rowOpacity), labelColor);
            Ui.drawStepper(ex, font, sx, propRowY(rowOpacity), sw, sh,
                    Math.round(widget.backgroundOpacity * 100.0f) + "%", mx, my, active);

            // 7: Border colour
            drawSwatchRow(ex, rowBorderCol, LABEL_BORDER_COLOR, widget.borderColor, active, mx, my);

            // 8: Border thickness
            Ui.text(ex, font, "Border", x, propTextY(rowBorder), labelColor);
            Ui.drawStepper(ex, font, sx, propRowY(rowBorder), sw, sh,
                    widget.borderThickness <= 0 ? "Off" : widget.borderThickness + " px", mx, my, active);

            // 9: Corner radius
            Ui.text(ex, font, "Radius", x, propTextY(rowRadius), labelColor);
            Ui.drawStepper(ex, font, sx, propRowY(rowRadius), sw, sh,
                    widget.cornerRadius + " px", mx, my, active);

            // 10: Padding
            Ui.text(ex, font, "Padding", x, propTextY(rowPadding), labelColor);
            Ui.drawStepper(ex, font, sx, propRowY(rowPadding), sw, sh,
                    widget.padding + " px", mx, my, active);

            // 11: Style toggles (Keystrokes has no Bg toggle)
            String[] styleLabels = STYLE_TOGGLES;
            for (int i = 0; i < styleLabels.length; i++) {
                boolean value = switch (styleLabels[i]) {
                    case "Bg" -> widget.backdrop();
                    case "Shadow" -> widget.shadow();
                    default -> widget.chroma;
                };
                drawToggle(ex, rowStyle, styleLabels, i, value, active, mx, my);
            }

            // 12+: widget-specific option rows (colours, alignment, extra switches)
            List<WidgetOption> options = widgetOptions(selectedWidget, widget);
            for (int i = 0; i < options.size(); i++) {
                WidgetOption opt = options.get(i);
                int row = widgetOptionRow(i);
                if (opt.kind() == OPT_TOGGLE) {
                    drawToggle(ex, row, new String[]{opt.label()}, 0, opt.getter().getAsBoolean(), active, mx, my);
                } else if (opt.kind() == OPT_SWATCH) {
                    drawSwatchRow(ex, row, opt.label(), opt.textGetter().get(), active, mx, my);
                } else {
                    drawAlignRow(ex, row, opt.textGetter().get(), active, mx, my);
                }
            }

            if (!active && propRowY(propRowCount()) + 10 < bodyBottom() - 2) {
                Ui.text(ex, font, "Enable to edit its style.", x, propRowY(propRowCount()), Ui.AMBER);
            }
        }
    }

    /**
     * Properties pane for the Block Outlines card. The settings live in {@link
     * ClientConfig.PvpConfig} (global, not per-profile) and are laid out on the same shared rows
     * as other widgets: row {@code PROP_SCALE} = Color swatches, row {@code PROP_TEXT_SCALE} =
     * Width stepper, followed by a hint.
     */
    private void renderBlockOutlineProperties(GuiGraphicsExtractor ex, int mx, int my) {
        int x = propsX();
        int w = propsW();
        ClientConfig.PvpConfig pvp = working.pvp;
        String id = ClientConfig.BLOCK_OUTLINES_ID;

        String label = widgetLabel(id);
        Ui.textShadow(ex, font, label, x, propTopY(), Ui.TEXT);
        String pill = pvp.blockOutlines ? "ON" : "OFF";
        int pillW = font.width(pill);
        if (w > font.width(label) + pillW + 10) {
            Ui.text(ex, font, pill, x + w - pillW, propTopY() + 1, pvp.blockOutlines ? Ui.GREEN : Ui.MUTED);
        }

        if (propPreviewH() > 0) {
            renderBlockOutlinePreview(ex, x, propTopY() + 12, w, propPreviewH());
            Ui.text(ex, font, Ui.fit(font, widgetDescription(id), w), x,
                    propTopY() + 12 + propPreviewH() + 3, Ui.MUTED);
        }

        // The outline is only drawn when both this switch and the master HUD switch are on.
        boolean active = pvp.blockOutlines && working.enabled;
        int labelColor = active ? Ui.TEXT_DIM : Ui.MUTED;
        int sw = propStepperW();
        int sx = propStepperX();
        int sh = propStepperH();

        int rowColor = propRow(PROP_SCALE);
        drawSwatchRow(ex, rowColor, "Color", pvp.blockOutlineColor, active, mx, my);

        int rowWidth = propRow(PROP_TEXT_SCALE);
        Ui.text(ex, font, "Width", x, propTextY(rowWidth), labelColor);
        Ui.drawStepper(ex, font, sx, propRowY(rowWidth), sw, sh,
                pvp.blockOutlineWidth + " / " + ClientConfig.BLOCK_OUTLINE_MAX_WIDTH, mx, my, active);

        int hintRow = propRow(PROP_X);
        if (hintRow >= 0 && propRowY(hintRow) + 9 <= bodyBottom()) {
            String hint = active ? "Width 2 matches vanilla." : "Turn Block Outlines on to edit.";
            Ui.text(ex, font, Ui.fit(font, hint, w), x, propRowY(hintRow), active ? Ui.MUTED : Ui.AMBER);
        }
    }

    /** Isometric wireframe cube in the outline's colour and relative thickness. */
    private void renderBlockOutlinePreview(GuiGraphicsExtractor ex, int x, int y, int w, int h) {
        Ui.roundedFrame(ex, x, y, w, h, 5, Ui.PANEL_INNER, Ui.BORDER_SOFT, 1);
        ClientConfig.PvpConfig pvp = working.pvp;
        boolean active = pvp.blockOutlines && working.enabled;
        String hex = ClientConfig.normalizeHex(pvp.blockOutlineColor, "#ffffff");
        int rgb = Integer.parseInt(hex.substring(1), 16);
        int color = active ? (0xFF000000 | rgb) : 0x55FFFFFF;
        float size = Math.min(12.0f, h * 0.28f);
        float cx = x + w * 0.5f;
        float cy = y + h * 0.5f;
        float halfW = size * 0.866f; // cos(30 deg)
        float halfH = size * 0.5f;
        // Top face: top vertex, right, centre, left.
        float tx = cx;
        float ty = cy - size;
        float rx = cx + halfW;
        float ry = cy - halfH;
        float mxp = cx;
        float myp = cy;
        float lx = cx - halfW;
        float ly = cy - halfH;
        // Side edges down to the bottom vertex.
        float by = cy + size;
        float lby = cy + halfH;
        float rby = cy + halfH;
        float th = Math.max(1.0f, pvp.blockOutlineWidth * 0.5f);
        Shapes.segment(ex, tx, ty, rx, ry, th, color);
        Shapes.segment(ex, rx, ry, mxp, myp, th, color);
        Shapes.segment(ex, mxp, myp, lx, ly, th, color);
        Shapes.segment(ex, lx, ly, tx, ty, th, color);
        Shapes.segment(ex, lx, ly, lx, lby, th, color);
        Shapes.segment(ex, rx, ry, rx, rby, th, color);
        Shapes.segment(ex, mxp, myp, mxp, by, th, color);
        Shapes.segment(ex, lx, lby, mxp, by, th, color);
        Shapes.segment(ex, rx, rby, mxp, by, th, color);
    }

    /** Draws the selected mod inside a rounded preview box, scaled down to fit. */
    private void renderWidgetPreview(GuiGraphicsExtractor ex, int x, int y, int w, int h) {
        Ui.roundedFrame(ex, x, y, w, h, 5, Ui.PANEL_INNER, Ui.BORDER_SOFT, 1);
        ClientConfig.HudWidget widget = editingProfile().widget(selectedWidget);
        if (widget == null || minecraft == null) {
            return;
        }
        if (isPlanned(selectedWidget)) {
            Ui.textCentered(ex, font, "Preview coming soon", x + w / 2, y + (h - 9) / 2 + 1, Ui.MUTED);
            return;
        }
        ClientConfig.HudWidget preview = widget.copy();
        preview.x = 0.0f;
        preview.y = 0.0f;
        int[] b = HudRenderer.widgetBounds(minecraft, working, selectedWidget, preview);
        float bw = Math.max(1.0f, b[2]);
        float bh = Math.max(1.0f, b[3]);
        float zoom = Math.max(0.15f, Math.min(1.0f, Math.min((w - 8) / bw, (h - 6) / bh)));
        float ox = x + (w - bw * zoom) / 2.0f;
        float oy = y + (h - bh * zoom) / 2.0f;
        ex.pose().pushMatrix();
        ex.pose().translate(ox, oy);
        ex.pose().scale(zoom, zoom);
        HudRenderer.renderWidget(ex, minecraft, working, selectedWidget, preview, true, 1.0f);
        ex.pose().popMatrix();
    }

    private void drawSwatchRow(GuiGraphicsExtractor ex, int rowIndex, String label, String selected,
                               boolean active, int mx, int my) {
        Ui.text(ex, font, label, propsX(), propTextY(rowIndex), active ? Ui.TEXT_DIM : Ui.MUTED);
        int step = swatchRowStep(label);
        if (step > 0) {
            Ui.drawSwatches(ex, swatchRowX(label), swatchRowY(rowIndex, step), step, selected, mx, my, active);
        }
    }

    private void drawToggle(
            GuiGraphicsExtractor ex,
            int rowIndex,
            String[] labels,
            int index,
            boolean value,
            boolean active,
            int mx,
            int my
    ) {
        int[] r = toggleRect(rowIndex, labels, index);
        int y = propRowY(rowIndex) + Math.max(0, (propRowH() - 9) / 2);
        boolean hover = active && Ui.inRect(mx, my, r[0], y, r[2], 10);
        if (hover) {
            Ui.fill(ex, r[0] - 2, y - 1, r[0] + r[2] + 2, y + 11, Ui.ROW_HOVER);
        }
        Ui.drawCheckbox(ex, r[0], y, value && active, !active);
        Ui.text(ex, font, labels[index], r[0] + 12, y, !active ? Ui.MUTED : (value ? Ui.TEXT : Ui.TEXT_DIM));
    }

    /** "Align" row: label on the left, a rounded pill on the right showing Left / Center / Right. */
    private void drawAlignRow(GuiGraphicsExtractor ex, int rowIndex, String value, boolean active, int mx, int my) {
        Ui.text(ex, font, "Align", propsX(), propTextY(rowIndex), active ? Ui.TEXT_DIM : Ui.MUTED);
        int[] r = optionCycleRect(rowIndex);
        boolean hover = active && Ui.inRect(mx, my, r[0], r[1], r[2], r[3]);
        int bg = !active ? 0xFF12151E : (hover ? Ui.ACCENT_HOVER : Ui.ACCENT_DIM);
        Ui.roundedFrame(ex, r[0], r[1], r[2], r[3], Math.min(6, r[3] / 2), bg, 0, 0);
        Ui.textCentered(ex, font, value, r[0] + r[2] / 2, r[1] + (r[3] - 8) / 2, active ? Ui.ON_ACCENT : Ui.MUTED);
    }

    // Vanilla HUD tab ----------------------------------------------------

    private void renderVanillaTab(GuiGraphicsExtractor ex, int mx, int my) {
        ClientConfig.HudProfile profile = editingProfile();
        for (int i = 0; i < ClientConfig.VANILLA_IDS.size(); i++) {
            String id = ClientConfig.VANILLA_IDS.get(i);
            ClientConfig.VanillaElement el = profile.element(id);
            if (el == null) {
                continue;
            }
            int[] r = vanillaRowRect(i);
            boolean selected = id.equals(selectedVanilla);
            boolean planned = ClientConfig.isPlannedVanilla(id);
            boolean hover = Ui.inRect(mx, my, r[0], r[1], r[2], r[3]);
            // Selection is an outline only: the row keeps its normal fill.
            int bg;
            if (planned) {
                bg = hover && !selected ? 0xFF1C2438 : 0xFF141A28;
            } else {
                bg = hover && !selected ? Ui.ROW_HOVER : Ui.ROW_BG;
            }
            Ui.roundedFrame(ex, r[0], r[1], r[2], r[3], 4, bg,
                    selected ? Ui.ACCENT : (hover ? Ui.BORDER : Ui.BORDER_SOFT), 1);
            String label = vanillaLabel(id) + (planned ? " (soon)" : "");
            int labelColor = planned ? Ui.MUTED : (el.hidden ? Ui.TEXT_DIM : Ui.TEXT);
            int swX = vanillaSwitchX(r);
            int swY = vanillaSwitchY(r);
            Ui.text(ex, font, Ui.fit(font, label, swX - 4 - (r[0] + 6)), r[0] + 6,
                    r[1] + (r[3] - 9) / 2 + 1, labelColor);
            Ui.drawSwitch(ex, swX, swY, !el.hidden && !planned, !planned,
                    Ui.switchHit(mx, my, swX, swY));
        }
        renderVanillaProperties(ex, mx, my);
    }

    private void renderVanillaProperties(GuiGraphicsExtractor ex, int mx, int my) {
        int x = propsX();
        int w = propsW();
        String id = selectedVanilla;
        ClientConfig.VanillaElement el = editingProfile().element(id);
        if (el == null) {
            return;
        }
        boolean planned = ClientConfig.isPlannedVanilla(id);
        int[] resetAll = vanillaResetRect();
        String label = vanillaLabel(id);
        Ui.textShadow(ex, font, label, x, propTopY(), Ui.TEXT);

        String pill;
        int pillColor;
        if (planned) {
            pill = "PLANNED";
            pillColor = Ui.AMBER;
        } else if (el.hidden) {
            pill = "HIDDEN";
            pillColor = Ui.MUTED;
        } else {
            pill = "SHOWN";
            pillColor = Ui.GREEN;
        }
        int pillW = font.width(pill);
        if (w > font.width(label) + pillW + 10) {
            Ui.text(ex, font, pill, x + w - pillW, propTopY() + 1, pillColor);
        }

        if (planned) {
            int y = propRowY(VPROP_SHOWN);
            Ui.text(ex, font, "Not hooked yet.", x, y, Ui.MUTED);
            Ui.text(ex, font, "Planned for a future update.", x, y + 11, Ui.MUTED);
        } else {
            boolean active = working.enabled;
            drawToggle(ex, VPROP_SHOWN, new String[]{"Shown"}, 0, !el.hidden, active, mx, my);
            boolean editable = active && !el.hidden;
            int labelColor = editable ? Ui.TEXT_DIM : Ui.MUTED;
            int sw = propStepperW();
            int sx = propStepperX();
            int sh = propStepperH();

            Ui.text(ex, font, "Scale", x, propTextY(VPROP_SCALE), labelColor);
            Ui.drawStepper(ex, font, sx, propRowY(VPROP_SCALE), sw, sh,
                    String.format(Locale.ROOT, "%.2fx", el.scale), mx, my, editable);
            Ui.text(ex, font, "Offset X", x, propTextY(VPROP_X), labelColor);
            Ui.drawStepper(ex, font, sx, propRowY(VPROP_X), sw, sh,
                    String.valueOf(Math.round(el.offsetX)), mx, my, editable);
            Ui.text(ex, font, "Offset Y", x, propTextY(VPROP_Y), labelColor);
            Ui.drawStepper(ex, font, sx, propRowY(VPROP_Y), sw, sh,
                    String.valueOf(Math.round(el.offsetY)), mx, my, editable);

            int[] reset = resetElementRect();
            Ui.drawButton(ex, font, "Reset position", reset[0], reset[1], reset[2], reset[3], mx, my, false, !editable);

            int noteY = resetAll[1] + resetAll[3] + 8;
            String[] notes = {
                    "Wraps the real game HUD, so content stays intact.",
                    "Scales around the element's natural anchor.",
                    "Saved per profile; auto-switches with the server."
            };
            for (String note : notes) {
                if (noteY + 9 < bodyBottom() - 2) {
                    Ui.text(ex, font, Ui.fit(font, note, w), x, noteY, Ui.MUTED);
                    noteY += 10;
                }
            }
        }

        // Resets every vanilla element in this profile; HUD mods are untouched.
        Ui.drawButton(ex, font, vanillaResetConfirm ? "Click again to confirm" : "Reset vanilla HUD",
                resetAll[0], resetAll[1], resetAll[2], resetAll[3], mx, my, vanillaResetConfirm, false);
    }

    // Profiles tab -------------------------------------------------------

    private void renderProfilesTab(GuiGraphicsExtractor ex, int mx, int my) {
        List<ClientConfig.HudProfile> profiles = working.profiles;
        int visible = visibleProfileRows();
        int maxScroll = Math.max(0, profiles.size() - visible);
        profileScroll = Ui.clamp(profileScroll, 0, maxScroll);
        ClientConfig.HudProfile resolved = working.profileForCurrentServer();

        // List caption + state of the selected profile
        Ui.text(ex, font, "HUD layouts", contentX0(), bodyY(), Ui.MUTED);
        ClientConfig.HudProfile selectedProfile = editingProfile();
        String statePill;
        int stateColor;
        if (selectedProfile == resolved) {
            statePill = "ACTIVE";
            stateColor = Ui.GREEN;
        } else if (selectedProfile == profiles.get(0)) {
            statePill = "DEFAULT";
            stateColor = Ui.ACCENT_HOVER;
        } else {
            statePill = "IDLE";
            stateColor = Ui.MUTED;
        }
        Ui.text(ex, font, statePill, contentX0() + listW() - font.width(statePill), bodyY(), stateColor);

        for (int i = 0; i < visible && profileScroll + i < profiles.size(); i++) {
            ClientConfig.HudProfile profile = profiles.get(profileScroll + i);
            if (profile == null) {
                continue;
            }
            int[] r = profileRowRect(i);
            boolean selected = profileScroll + i == profileIndex;
            boolean hover = Ui.inRect(mx, my, r[0], r[1], r[2], r[3]);
            // Selection is an outline only: the row keeps its normal fill.
            Ui.roundedFrame(ex, r[0], r[1], r[2], r[3], 5, hover && !selected ? Ui.ROW_HOVER : Ui.ROW_BG,
                    selected ? Ui.ACCENT : 0, selected ? 1 : 0);
            String name = profile.name == null ? "Profile" : profile.name;
            String right = "";
            if (profile == resolved) {
                right = "active";
            }
            int rightW = right.isEmpty() ? 0 : font.width(right) + 6;
            Ui.text(ex, font, Ui.fit(font, (profile == profiles.get(0) ? "* " : "") + name, r[2] - 10 - rightW),
                    r[0] + 4, r[1] + (r[3] - 9) / 2 + 1, selected ? Ui.TEXT : Ui.TEXT_DIM);
            if (!right.isEmpty()) {
                Ui.text(ex, font, right, r[0] + r[2] - 4 - font.width(right), r[1] + (r[3] - 9) / 2 + 1, Ui.GREEN);
            }
        }
        if (profiles.size() > visible) {
            int[] bar = {contentX0() + listW() + 2, bodyY() + 14, 2, visible * PROFILE_ROW_H};
            Ui.fill(ex, bar[0], bar[1], bar[0] + bar[2], bar[1] + bar[3], 0x33FFFFFF);
            int thumbH = Math.max(8, Math.round(bar[3] * (float) visible / profiles.size()));
            int thumbY = bar[1] + Math.round((bar[3] - thumbH) * (maxScroll == 0 ? 0.0f : (float) profileScroll / maxScroll));
            Ui.fill(ex, bar[0], thumbY, bar[0] + bar[2], thumbY + thumbH, Ui.ACCENT);
        }
        Ui.text(ex, font, Ui.fit(font, "* = default layout", listW()), contentX0(), bodyY() + 15 + visible * PROFILE_ROW_H + 1, Ui.MUTED);

        // Details pane
        int x = propsX();
        int w = propsW();
        ClientConfig.HudProfile profile = selectedProfile;
        String name = profile.name == null || profile.name.isEmpty() ? "(unnamed)" : profile.name;
        Ui.textShadow(ex, font, Ui.fit(font, name, w), x, propTopY(), Ui.TEXT);

        int fieldTextDy = (14 - 9) / 2;
        Ui.text(ex, font, "Name", x, profileFieldY(0) + fieldTextDy, Ui.TEXT_DIM);
        drawTextField(ex, profileFieldRect(0), profile.name, "Profile name", profileField == 1, mx, my);

        Ui.text(ex, font, "Server", x, profileFieldY(1) + fieldTextDy, Ui.TEXT_DIM);
        drawTextField(ex, profileFieldRect(1), profile.server, "none (default only)", profileField == 2, mx, my);

        // Auto / pin toggle
        int[] pin = profilePinRect();
        boolean auto = working.activeProfile == null || working.activeProfile.isEmpty();
        boolean pinHover = Ui.inRect(mx, my, pin[0], pin[1], pin[2], pin[3]);
        Ui.roundedFrame(ex, pin[0], pin[1], pin[2], pin[3], 5, pinHover ? Ui.ROW_HOVER : Ui.ROW_BG, 0, 0);
        Ui.drawCheckbox(ex, pin[0] + 4, pin[1] + (pin[3] - 8) / 2, auto, false);
        String pinLabel = auto ? "Auto-switch by server" : "Pinned to \"" + (working.profileById(working.activeProfile) == null
                ? "?" : working.profileById(working.activeProfile).name) + "\"";
        Ui.text(ex, font, Ui.fit(font, pinLabel, pin[2] - 22), pin[0] + 16, pin[1] + (pin[3] - 9) / 2 + 1,
                auto ? Ui.TEXT : Ui.AMBER);
        if (!auto && pinHover) {
            Ui.outline(ex, pin[0] + 1, pin[1] + 1, pin[2] - 2, pin[3] - 2, Ui.ACCENT_DIM);
        }

        // New / Duplicate / Delete
        int[] add = profileButtonRect(3, 0, 3);
        int[] dup = profileButtonRect(3, 1, 3);
        int[] del = profileButtonRect(3, 2, 3);
        Ui.drawButton(ex, font, "New", add[0], add[1], add[2], add[3], mx, my, false, false);
        Ui.drawButton(ex, font, "Duplicate", dup[0], dup[1], dup[2], dup[3], mx, my, false, false);
        Ui.drawButton(ex, font, "Delete", del[0], del[1], del[2], del[3], mx, my, false, profileIndex <= 0);

        // Help text (fits between the buttons row and the Copy / Paste row)
        int ty = profileActionsY() + 16 + 5;
        String[] help = {
                "A server profile is used automatically when the",
                "address you join contains its Server text.",
                "Leave Server empty to keep it manual.",
                "Pin any profile to use it everywhere."
        };
        for (String line : help) {
            if (ty + 9 < profileCopyY() - 2) {
                Ui.text(ex, font, Ui.fit(font, line, w), x, ty, Ui.MUTED);
            }
            ty += 10;
        }

        // Copy / Paste config
        int[] copy = profileButtonRect(5, 0, 2);
        int[] paste = profileButtonRect(5, 1, 2);
        Ui.drawButton(ex, font, "Copy config", copy[0], copy[1], copy[2], copy[3], mx, my, false, false);
        Ui.drawButton(ex, font, "Paste config", paste[0], paste[1], paste[2], paste[3], mx, my, false, false);
        int stageY = bodyBottom() - 10;
        if (stageY >= profileCopyY() + 16) {
            Ui.text(ex, font, Ui.fit(font, "Copy exports the whole config JSON; Paste imports it.", w), x, stageY, Ui.MUTED);
        }
    }

    // PvP tab ------------------------------------------------------------

    private void renderPvpTab(GuiGraphicsExtractor ex, int mx, int my) {
        ClientConfig.PvpConfig pvp = working.pvp;

        int[] r0 = optionRow(0);
        drawOptionRow(ex, r0, "Toggle Sprint", "Sprint on W", pvp.toggleSprint, mx, my, false);
        int[] r1 = optionRow(1);
        drawOptionRow(ex, r1, "Toggle Sneak", "Latch sneak", pvp.toggleSneak, mx, my, false);
        int[] r2 = optionRow(2);
        drawOptionRow(ex, r2, "Custom Crosshair", "Hide vanilla crosshair", pvp.customCrosshair, mx, my, false);

        // Crosshair colour row
        int[] r3 = optionRow(3);
        Ui.roundedFrame(ex, r3[0], r3[1], r3[2], r3[3], 5, Ui.ROW_BG, 0, 0);
        Ui.text(ex, font, "Crosshair color", r3[0] + 6, r3[1] + (r3[3] - 9) / 2 + 1, pvp.customCrosshair ? Ui.TEXT_DIM : Ui.MUTED);
        int step = pvpSwatchStep();
        int size = Ui.swatchSize(step);
        if (step > 0) {
            Ui.drawSwatches(ex, pvpSwatchX(0), r3[1] + (r3[3] - size) / 2, step, pvp.crosshairColor, mx, my, pvp.customCrosshair);
        }

        // Crosshair size row: a drag-able bar with a relative scale label instead of pixels.
        int[] r4 = optionRow(4);
        Ui.roundedFrame(ex, r4[0], r4[1], r4[2], r4[3], 5, Ui.ROW_BG, 0, 0);
        Ui.text(ex, font, "Crosshair size", r4[0] + 6, r4[1] + (r4[3] - 9) / 2 + 1, pvp.customCrosshair ? Ui.TEXT_DIM : Ui.MUTED);
        int[] cs = smallStepperRect(4);
        String sizeText = ClientConfig.formatPixelSize(pvp.crosshairPixelSize);
        Ui.text(ex, font, sizeText, cs[0] - 6 - font.width(sizeText), r4[1] + (r4[3] - 9) / 2 + 1,
                pvp.customCrosshair ? Ui.TEXT : Ui.MUTED);
        Ui.drawSlider(ex, cs[0], pvpSliderY(), cs[2], PVP_SLIDER_H,
                ClientConfig.pixelSizeProgress(pvp.crosshairPixelSize), mx, my, pvp.customCrosshair);

        // Crosshair invert colour: only meaningful while the custom crosshair is on.
        int[] r5 = optionRow(5);
        drawOptionRow(ex, r5, "Invert color", "Inverts what is behind it", pvp.crosshairInvert, mx, my, !pvp.customCrosshair);

        // Planned module
        int[] r6 = optionRow(6);
        drawOptionRow(ex, r6, "Freelook", "Planned - not implemented yet", pvp.freelook, mx, my, true);

        // Crosshair preview + designer button
        if (crosshairAreaVisible()) {
            int[] pv = crosshairPreviewRect();
            Ui.frame(ex, pv[0], pv[1], pv[2], pv[3], Ui.FIELD_BG, Ui.BORDER_SOFT);
            int cx = pv[0] + pv[2] / 2;
            int cy = pv[1] + pv[3] / 2;
            Ui.fill(ex, pv[0] + 1, cy, pv[0] + pv[2] - 1, cy + 1, 0x14FFFFFF);
            Ui.fill(ex, cx, pv[1] + 1, cx + 1, pv[1] + pv[3] - 1, 0x14FFFFFF);
            if (pvp.customCrosshair) {
                int grid = ClientConfig.normalizeGrid(pvp.crosshairGrid);
                float realSize = grid * ClientConfig.clampPixelSize(pvp.crosshairPixelSize);
                int zoom = Ui.clamp((int) ((Math.min(pv[2], pv[3]) - 8) / Math.max(1.0f, realSize)), 1, 6);
                HudRenderer.drawCrosshair(ex, cx, cy, pvp, zoom);
            } else {
                Ui.textCentered(ex, font, "Crosshair off", cx, cy - 4, Ui.MUTED);
            }
            int[] ce = crosshairEditRect();
            Ui.drawButton(ex, font, "Customize Crosshair", ce[0], ce[1], ce[2], ce[3], mx, my, false, false);
            int hintY = ce[1] + 20;
            if (hintY + 9 < bodyBottom()) {
                Ui.text(ex, font, Ui.fit(font, "Presets + pixel painter", ce[2]), ce[0], hintY, Ui.MUTED);
            }
        }
    }

    // Survival tab -------------------------------------------------------

    private void renderSurvivalTab(GuiGraphicsExtractor ex, int mx, int my) {
        ClientConfig.SurvivalConfig survival = working.survival;

        int[] r0 = optionRow(0);
        drawOptionRow(ex, r0, "Zoom", "Hold " + AetherisClientMod.keyName(working.keybinds.zoom),
                survival.zoomEnabled, mx, my, false);

        // Zoom FOV multiplier row
        int[] r1 = optionRow(1);
        Ui.roundedFrame(ex, r1[0], r1[1], r1[2], r1[3], 5, Ui.ROW_BG, 0, 0);
        String zoomText = String.format(Locale.ROOT, "%.2fx", survival.zoomFovMultiplier);
        Ui.text(ex, font, "Zoom FOV", r1[0] + 6, r1[1] + (r1[3] - 9) / 2 + 1, survival.zoomEnabled ? Ui.TEXT_DIM : Ui.MUTED);
        int[] zf = smallStepperRect(1);
        Ui.drawStepper(ex, font, zf[0], zf[1], zf[2], zf[3], zoomText, mx, my, survival.zoomEnabled);

        int[] r2 = optionRow(2);
        drawOptionRow(ex, r2, "Fullbright", "Lift gamma to max", survival.fullbright, mx, my, false);
        int[] r3 = optionRow(3);
        drawOptionRow(ex, r3, "Waypoints", "List in the HUD", survival.waypointsEnabled, mx, my, false);

        // Add waypoint button
        int[] add = addWaypointRect();
        boolean canAdd = minecraft != null && minecraft.player != null && survival.waypoints.size() < 64;
        Ui.drawButton(ex, font, "Add waypoint here", add[0], add[1], add[2], add[3], mx, my, false, !canAdd);

        // Waypoint list
        List<ClientConfig.Waypoint> waypoints = survival.waypoints;
        int visible = Math.min(waypoints.size(), maxVisibleWaypoints());
        for (int i = 0; i < visible; i++) {
            ClientConfig.Waypoint wp = waypoints.get(i);
            if (wp == null) {
                continue;
            }
            int y = waypointListY() + i * waypointRowH();
            int rowRight = contentX0() + rowW();
            if (i % 2 == 0) {
                Ui.fill(ex, contentX0(), y, rowRight, y + waypointRowH(), Ui.ROW_BG);
            }
            String text = wp.name + "  (" + Math.round(wp.x) + ", " + Math.round(wp.y) + ", " + Math.round(wp.z) + ")";
            Ui.text(ex, font, Ui.fit(font, text, rowW() - 22), contentX0() + 4, y + 2, survival.waypointsEnabled ? Ui.TEXT_DIM : Ui.MUTED);
            int[] rm = waypointRemoveRect(i);
            boolean hover = Ui.inRect(mx, my, rm[0], rm[1], rm[2], rm[3]);
            Ui.frame(ex, rm[0], rm[1], rm[2], rm[3], hover ? 0xFF3A1C24 : Ui.FIELD_BG, hover ? Ui.RED : Ui.BORDER);
            Ui.textCentered(ex, font, "x", rm[0] + rm[2] / 2, rm[1] + 1, hover ? Ui.RED : Ui.TEXT_DIM);
        }
        if (waypoints.size() > visible) {
            int y = waypointListY() + visible * waypointRowH();
            if (y + 9 <= bodyBottom()) {
                Ui.text(ex, font, "+" + (waypoints.size() - visible) + " more (remove some to see them)", contentX0() + 4, y + 2, Ui.MUTED);
            }
        } else if (waypoints.isEmpty()) {
            int y = waypointListY();
            if (y + 9 <= bodyBottom()) {
                Ui.text(ex, font, "No waypoints yet.", contentX0() + 4, y + 2, Ui.MUTED);
            }
        }
    }

    // Settings tab -------------------------------------------------------

    private void renderSettingsTab(GuiGraphicsExtractor ex, int mx, int my) {
        ClientConfig.Keybinds kb = working.keybinds;
        drawKeyRow(ex, 0, "Menu key", "Opens this menu in game", kb.menu, listeningKey == 1, mx, my);
        drawKeyRow(ex, 1, "Zoom key", "Hold to zoom (Survival tab)", kb.zoom, listeningKey == 2, mx, my);
        drawKeyRow(ex, 2, "Toggle HUD key", "Turns the whole HUD on/off", kb.toggleHud, listeningKey == 3, mx, my);

        int hintY = optionRow(3)[1] + 2;
        String hint = listeningKey != 0
                ? "Press the new key now. Esc cancels."
                : "Click a key button, then press the key you want.";
        Ui.text(ex, font, Ui.fit(font, hint, rowW()), contentX0() + 2, hintY, listeningKey != 0 ? Ui.ACCENT_HOVER : Ui.MUTED);

        int[] copy = settingsButtonRect(4, 0, 2);
        int[] paste = settingsButtonRect(4, 1, 2);
        Ui.drawButton(ex, font, "Copy config", copy[0], copy[1], copy[2], copy[3], mx, my, false, false);
        Ui.drawButton(ex, font, "Paste config", paste[0], paste[1], paste[2], paste[3], mx, my, false, false);

        int[] reset = settingsButtonRect(5, 0, 1);
        Ui.drawButton(ex, font, resetConfirm ? "Click again to confirm" : "Reset all to defaults",
                reset[0], reset[1], reset[2], reset[3], mx, my, false, false);

        int ty = optionRow(6)[1] + 2;
        String[] notes = {
                "Copy puts the whole config JSON on the clipboard;",
                "Paste imports a config JSON copied from Aetheris.",
                "Reset restores defaults for every tab and profile;",
                "Revert (before Done) still discards any change.",
                "Config file: config/aetheris-client.json"
        };
        for (String line : notes) {
            if (ty + 9 <= bodyBottom()) {
                Ui.text(ex, font, Ui.fit(font, line, rowW()), contentX0() + 2, ty, Ui.MUTED);
            }
            ty += 10;
        }
    }

    private void drawKeyRow(GuiGraphicsExtractor ex, int row, String label, String hint, int code,
                            boolean listening, int mx, int my) {
        int[] r = optionRow(row);
        Ui.roundedFrame(ex, r[0], r[1], r[2], r[3], 5, Ui.ROW_BG, 0, 0);
        int ty = r[1] + (r[3] - 9) / 2 + 1;
        Ui.text(ex, font, label, r[0] + 6, ty, Ui.TEXT);
        int[] kb = keyButtonRect(row);
        int labelRight = r[0] + 6 + font.width(label) + 6;
        if (!listening && hint != null && labelRight + font.width(hint) + 6 < kb[0]) {
            Ui.text(ex, font, hint, labelRight, ty, Ui.MUTED);
        }
        String value = listening ? "Press a key..." : AetherisClientMod.keyName(code);
        Ui.drawButton(ex, font, value, kb[0], kb[1], kb[2], kb[3], mx, my, listening, false);
    }

    // Shared rows --------------------------------------------------------

    private void drawOptionRow(
            GuiGraphicsExtractor ex,
            int[] r,
            String label,
            String hint,
            boolean value,
            double mx,
            double my,
            boolean disabled
    ) {
        boolean hover = !disabled && Ui.inRect(mx, my, r[0], r[1], r[2], r[3]);
        Ui.roundedFrame(ex, r[0], r[1], r[2], r[3], 5, hover ? Ui.ROW_HOVER : Ui.ROW_BG, 0, 0);
        Ui.drawCheckbox(ex, r[0] + 4, r[1] + (r[3] - 8) / 2, value && !disabled, disabled);
        int ty = r[1] + (r[3] - 9) / 2 + 1;
        Ui.text(ex, font, label, r[0] + 16, ty, disabled ? Ui.MUTED : (value ? Ui.TEXT : Ui.TEXT_DIM));
        if (hint != null && !disabled) {
            int hintW = font.width(hint);
            int hx = r[0] + r[2] - 6 - hintW;
            if (hx > r[0] + 16 + font.width(label) + 8) {
                Ui.text(ex, font, hint, hx, ty, Ui.MUTED);
            }
        }
    }

    private void renderFooter(GuiGraphicsExtractor ex, int mx, int my) {
        int fy = footerY();
        Ui.fill(ex, contentX0(), fy - 5, contentX1(), fy - 4, Ui.BORDER_SOFT);

        int[] revert = revertButtonRect();
        int leftMax = revert[0] - 6 - contentX0();
        if (leftMax > 20) {
            String left = status != null ? status : "Done or Esc saves";
            Ui.text(ex, font, Ui.fit(font, left, leftMax), contentX0(), fy + 4, status != null ? statusColor : Ui.MUTED);
        }
        Ui.drawButton(ex, font, "Revert", revert[0], revert[1], revert[2], revert[3], mx, my, false, false);
        int[] done = doneButtonRect();
        Ui.drawButton(ex, font, "Done", done[0], done[1], done[2], done[3], mx, my, true, false);
    }

    // ------------------------------------------------------------------
    // Helpers
    // ------------------------------------------------------------------

    static String widgetLabel(String id) {
        return switch (id) {
            case "keystrokes" -> "Keystrokes";
            case "cpsCounter" -> "CPS Counter";
            case "fpsCounter" -> "FPS Counter";
            case "pingDisplay" -> "Ping";
            case "serverInfo" -> "Server Stats";
            case "armorStatus" -> "Armor Status";
            case "potionEffects" -> "Potions";
            case "comboCounter" -> "Combo";
            case "reachDisplay" -> "Reach";
            case "coordinates" -> "Coordinates";
            case "waypoints" -> "Waypoints";
            case "minimap" -> "Minimap";
            case "timeWeather" -> "Time & Weather";
            case "itemInfo" -> "Item Info";
            case "clock" -> "Clock";
            case "memory" -> "Memory";
            case "sessionTime" -> "Session Time";
            case "direction" -> "Direction";
            case "biome" -> "Biome";
            case "saturation" -> "Saturation & Food";
            case ClientConfig.BLOCK_OUTLINES_ID -> "Block Outlines";
            default -> id;
        };
    }

    /** One-line description shown on mod cards and under the live preview. */
    static String widgetDescription(String id) {
        return switch (id) {
            case "keystrokes" -> "WASD + mouse key display.";
            case "cpsCounter" -> "Clicks per second.";
            case "fpsCounter" -> "Current frames per second.";
            case "pingDisplay" -> "Connection latency in ms.";
            case "serverInfo" -> "Server IP, ping and player count.";
            case "armorStatus" -> "Armor durability at a glance.";
            case "potionEffects" -> "Active potion effects and timers.";
            case "comboCounter" -> "Hit combo against players.";
            case "reachDisplay" -> "Distance of your last hit.";
            case "coordinates" -> "Overworld position XYZ.";
            case "waypoints" -> "Saved points from the Survival tab.";
            case "minimap" -> "Overhead map (planned).";
            case "timeWeather" -> "In-game time and weather.";
            case "itemInfo" -> "Held item name and durability.";
            case "clock" -> "Real-world clock time.";
            case "memory" -> "Used launcher JVM memory.";
            case "sessionTime" -> "How long you have been playing.";
            case "direction" -> "Facing direction (N/E/S/W).";
            case "biome" -> "Current biome name.";
            case "saturation" -> "Saturation and food level.";
            case ClientConfig.BLOCK_OUTLINES_ID -> "Coloured outline on the block you look at.";
            default -> "";
        };
    }

    static String vanillaLabel(String id) {
        return switch (id) {
            case "hotbar" -> "Hotbar";
            case "health" -> "Health Bar";
            case "hunger" -> "Hunger Bar";
            case "armor" -> "Armor Bar";
            case "air" -> "Air Bubbles";
            case "selectedItem" -> "Selected Item";
            case "actionBar" -> "Action Bar";
            case "title" -> "Title & Subtitle";
            case "bossBar" -> "Boss Bar";
            case "effects" -> "Potion Icons";
            case "scoreboard" -> "Scoreboard";
            case "chat" -> "Chat";
            case "tabList" -> "Tab List";
            case "subtitles" -> "Sound Subtitles";
            case "xp" -> "Experience Bar";
            default -> id;
        };
    }

    static boolean isPlanned(String id) {
        return "minimap".equals(id);
    }

    private static float snapScale(float value) {
        return snap(value, ClientConfig.WIDGET_MIN_SCALE, ClientConfig.WIDGET_MAX_SCALE);
    }

    private static float snapOpacity(float value) {
        return snap(value, 0.0f, 1.0f);
    }

    private static float snapRange(float value, float min, float max) {
        return snap(value, min, max);
    }

    private static float snap(float value, float min, float max) {
        float clamped = Math.max(min, Math.min(max, value));
        return Math.round(clamped * 100.0f) / 100.0f;
    }
}
