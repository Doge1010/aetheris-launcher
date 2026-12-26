package dev.aetheris.client.config;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.mojang.blaze3d.platform.InputConstants;
import net.fabricmc.loader.api.FabricLoader;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ServerData;

import java.io.IOException;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * JSON model persisted at {@code config/aetheris-client.json}.
 * The mod owns this file: it is written when the in-game Aetheris menu closes
 * (Right Shift → Done / Esc / Right Shift).
 *
 * <p>Since schema 2 every HUD setting lives in a {@link HudProfile}. The first profile is the
 * default layout; further profiles carry a server address pattern and are switched on
 * automatically when that server is joined, or manually by pinning them
 * ({@link #activeProfile}). Schema 1 files (top-level {@code widgets}) are migrated into the
 * default profile on load.</p>
 */
public final class ClientConfig {
    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();

    /**
     * Schema 6: Keystrokes style pass (0.5.9-0.6.0). Keystrokes tiles now use the shared
     * Backdrop/Border/Radius style like the FPS card, so no further migration is needed; the
     * number is kept so saved configs never move backwards.
     */
    public static final int SCHEMA_VERSION = 6;

    /** Version the loaded file was saved with (0 = missing); drives one-time migrations. */
    public int schemaVersion = 0;
    public boolean enabled = true;
    public PvpConfig pvp = new PvpConfig();
    public SurvivalConfig survival = new SurvivalConfig();
    public Keybinds keybinds = new Keybinds();
    /** First entry = default profile, the rest are server profiles. Never empty after load. */
    public List<HudProfile> profiles = new ArrayList<>();
    /** Manually pinned profile id, or "" to follow the server address automatically. */
    public String activeProfile = "";
    /** Schema 1 storage; migrated into the default profile on load and then cleared (not written back). */
    public Map<String, HudWidget> widgets = null;
    public Map<String, VanillaElement> vanilla = null;

    public static final class PvpConfig {
        public boolean toggleSprint = true;
        public boolean toggleSneak = false;
        /** Reserved: freelook is not implemented in the in-game mod yet. */
        public boolean freelook = false;
        public boolean customCrosshair = false;
        public String crosshairColor = "#ffffff";
        /** Pixel-painter canvas: odd number of cells per side (5-15). */
        public int crosshairGrid = 11;
        /**
         * Size of one painted cell on screen in GUI pixels (0.25-4.0, 0.25 steps). Values below
         * 1 render sub-pixel cells so the crosshair can be made smaller than one GUI pixel per
         * cell. Older configs stored whole numbers 1-4, which load unchanged.
         */
        public float crosshairPixelSize = 2.0f;
        /** Painted rows, top to bottom; each character is '#' (filled) or '.' (empty). */
        public List<String> crosshairPattern = null;
        /**
         * Invert whatever is behind the crosshair (screen-inversion blend) instead of painting
         * {@link #crosshairColor}; keeps the crosshair readable on both bright and dark scenes.
         */
        public boolean crosshairInvert = false;
        /**
         * Block outlines: replace vanilla's black target outline with a custom-coloured one drawn
         * by {@code BlockOutlineRenderer}. Off keeps the vanilla outline untouched.
         */
        public boolean blockOutlines = false;
        public String blockOutlineColor = "#ffffff";
        /** Outline thickness 1-5 (2 = vanilla thickness). */
        public int blockOutlineWidth = 2;
    }

    public static final class SurvivalConfig {
        public boolean zoomEnabled = true;
        public float zoomFovMultiplier = 0.25f;
        public boolean fullbright = false;
        public boolean waypointsEnabled = true;
        public List<Waypoint> waypoints = new ArrayList<>();
    }

    public static final class Waypoint {
        public String name = "Waypoint";
        public double x;
        public double y;
        public double z;
    }

    /** Key codes (GLFW) for the rebindable client keys; edited in Right Shift → Settings. */
    public static final class Keybinds {
        public int menu = InputConstants.KEY_RSHIFT;
        public int zoom = InputConstants.KEY_C;
        public int freelook = InputConstants.KEY_LALT;
        /** Toggles the whole HUD on/off; -1 = unbound. */
        public int toggleHud = -1;
    }

    /**
     * One HUD module's layout and styling. Styles are shared by every module (text, background
     * and border colours, background opacity, border thickness, corner radius, padding, text
     * size, chroma text) and older configs simply leave the new fields at their defaults.
     */
    public static final class HudWidget {
        public boolean enabled = false;
        public float x = 12.0f;
        public float y = 12.0f;
        public float scale = 1.0f;
        public String textColor = "#ffffff";
        /** Backdrop colour (RGB hex); the backdrop's transparency is {@link #backgroundOpacity}. */
        public String backgroundColor = "#0b0d12";
        /** Border colour (RGB hex); only drawn while {@link #borderThickness} is above 0. */
        public String borderColor = "#ffffff";
        public float backgroundOpacity = 0.45f;
        /** Border thickness in GUI pixels (0-4); 0 draws the subtle glass rim while the backdrop is on. */
        public int borderThickness = 0;
        /** Corner radius in GUI pixels (0-8) for the backdrop card and its border (Keystrokes: the key tiles). */
        public int cornerRadius = 6;
        /** Padding in GUI pixels (0-12) between the card edge and the content (Keystrokes: around the key grid). */
        public int padding = 5;
        /** Multiplier for the module's text only (0.50-2.00x); the whole box uses {@link #scale}. */
        public float textScale = 1.0f;
        /** Animated rainbow text colour; overrides {@link #textColor} while on. */
        public boolean chroma = false;
        /** Draw the frosted background: the backdrop card behind text widgets, or the frosted key tiles (Keystrokes). */
        public Boolean showBackground = true;
        public Boolean textShadow = true;
        /** Server Stats widget: which lines are shown. */
        public Boolean showAddress = true;
        public Boolean showPing = true;
        public Boolean showPlayers = true;
        /**
         * Keystrokes widget: show click CPS. With the LMB / RMB row on, the left and right counts
         * are shown inside the LMB and RMB keycaps; with the mouse row off, a strip under the keys.
         * Off unless toggled on.
         */
        public Boolean keystrokesCps = false;
        /** Keystrokes widget: draw the wide LMB / RMB row. */
        public Boolean keystrokesMouse = true;
        /** Keystrokes widget: draw a wide Space bar under the keys. */
        public Boolean keystrokesSpace = false;
        /** Keystrokes widget: colour of a pressed key (RGB hex). */
        public String pressColor = "#3d7bff";
        /**
         * Legacy keystrokes idle-tile colour, kept only so older configs still load. Idle key
         * tiles now use the shared Backdrop colour/Opacity (and Border/Rim), like the FPS card.
         */
        public String keyColor = "#161d2e";
        /** Text alignment inside the box: "left", "center" or "right". */
        public String textAlign = "left";
        /** Per-widget line options; null/missing falls back to the default accessor value. */
        public Boolean showLabel = true;
        public Boolean showDecimals = false;
        public Boolean showAxis = true;
        public Boolean showYaw = false;
        public Boolean showDurability = true;
        public Boolean showPercent = true;
        public Boolean showCount = true;
        public Boolean showDistance = true;
        public Boolean showCoordinates = true;
        public Boolean showTimers = true;
        public Boolean clockSeconds = false;
        public Boolean clock24h = true;
        public Boolean time24h = true;
        public Boolean showDate = true;
        public Boolean multiLineCoords = true;
        public Boolean showItemIcon = true;
        public Boolean showEffectIcon = true;
        /** Pinned to the top of the mod list with the favourites filter. */
        public boolean favorite = false;

        /** Whether the backdrop behind the widget is drawn. */
        public boolean backdrop() { return showBackground == null || showBackground; }
        /** Whether widget text uses the drop shadow. */
        public boolean shadow() { return textShadow == null || textShadow; }
        public boolean showAddress() { return showAddress == null || showAddress; }
        public boolean showPing() { return showPing == null || showPing; }
        public boolean showPlayers() { return showPlayers == null || showPlayers; }
        /** Keystrokes CPS line: only when explicitly turned on (missing/old configs show none). */
        public boolean showsKeystrokesCps() { return keystrokesCps != null && keystrokesCps; }
        public boolean showsKeystrokesMouse() { return keystrokesMouse == null || keystrokesMouse; }
        public boolean showsKeystrokesSpace() { return keystrokesSpace != null && keystrokesSpace; }
        public boolean labelOn() { return showLabel == null || showLabel; }
        public boolean decimalsOn() { return showDecimals != null && showDecimals; }
        public boolean axisOn() { return showAxis == null || showAxis; }
        public boolean yawOn() { return showYaw != null && showYaw; }
        public boolean durabilityOn() { return showDurability == null || showDurability; }
        public boolean percentOn() { return showPercent == null || showPercent; }
        public boolean countOn() { return showCount == null || showCount; }
        public boolean distanceOn() { return showDistance == null || showDistance; }
        public boolean coordinatesOn() { return showCoordinates == null || showCoordinates; }
        public boolean timersOn() { return showTimers == null || showTimers; }
        public boolean clockSecondsOn() { return clockSeconds != null && clockSeconds; }
        public boolean clock24hOn() { return clock24h == null || clock24h; }
        public boolean time24hOn() { return time24h == null || time24h; }
        public boolean dateOn() { return showDate == null || showDate; }
        public boolean multiLineCoordsOn() { return multiLineCoords == null || multiLineCoords; }
        public boolean itemIconOn() { return showItemIcon == null || showItemIcon; }
        public boolean effectIconOn() { return showEffectIcon == null || showEffectIcon; }

        /** Text alignment inside the box: 0 = left, 1 = center, 2 = right. */
        public int alignIndex() {
            if ("center".equalsIgnoreCase(textAlign)) return 1;
            if ("right".equalsIgnoreCase(textAlign)) return 2;
            return 0;
        }

        /** Cycles the text alignment left -> center -> right -> left. */
        public void cycleAlign() {
            int next = (alignIndex() + 1) % 3;
            textAlign = next == 1 ? "center" : next == 2 ? "right" : "left";
        }

        /** Deep copy (used for the live preview in the menu; never stored in the config). */
        public HudWidget copy() {
            HudWidget copy = GSON.fromJson(GSON.toJson(this), HudWidget.class);
            return copy == null ? new HudWidget() : copy;
        }
    }

    /**
     * Layout of one vanilla or server-drawn HUD element: hidden, shifted by an offset and scaled
     * around its natural pivot. Applied by Mixins around the original vanilla renderer, so
     * server scoreboards, boss bars and chat keep their real content.
     */
    public static final class VanillaElement {
        public boolean hidden = false;
        public float offsetX = 0.0f;
        public float offsetY = 0.0f;
        public float scale = 1.0f;

        public boolean isDefault() {
            return !hidden && Math.abs(offsetX) < 0.001f && Math.abs(offsetY) < 0.001f
                    && Math.abs(scale - 1.0f) < 0.001f;
        }
    }

    /** One complete HUD layout. The first profile is the default; others may match a server. */
    public static final class HudProfile {
        public String id = "";
        public String name = "Profile";
        /** Server address (or part of it, e.g. "hypixel") this profile switches on for; "" = none. */
        public String server = "";
        public Map<String, HudWidget> widgets = new LinkedHashMap<>();
        public Map<String, VanillaElement> vanilla = new LinkedHashMap<>();

        public HudWidget widget(String id) { return widgets == null ? null : widgets.get(id); }
        public VanillaElement element(String id) { return vanilla == null ? null : vanilla.get(id); }

        public HudProfile copy() {
            HudProfile copy = GSON.fromJson(GSON.toJson(this), HudProfile.class);
            return copy == null ? new HudProfile() : copy;
        }
    }

    // ------------------------------------------------------------------
    // Module and vanilla element catalogues
    // ------------------------------------------------------------------

    /** All HUD mod ids in the order shown by the in-game menu. */
    public static final List<String> WIDGET_IDS = List.of(
            "keystrokes", "cpsCounter", "fpsCounter", "pingDisplay", "serverInfo",
            "armorStatus", "potionEffects", "comboCounter", "reachDisplay",
            "coordinates", "waypoints", "minimap", "timeWeather", "itemInfo",
            "clock", "memory", "sessionTime", "direction", "biome", "saturation"
    );

    /** Widgets that are switched on out of the box. */
    private static final List<String> DEFAULT_ENABLED = List.of(
            "keystrokes", "fpsCounter", "cpsCounter", "coordinates"
    );

    /** Mod menu categories (index 0 = every mod, index 1 = favourites only). */
    public static final String[] CATEGORIES = {
            "All", "Favourites", "Combat", "Movement", "World", "Performance", "Misc"
    };

    /** Card in the Mods tab that edits the block-outline settings (stored in {@link PvpConfig}). */
    public static final String BLOCK_OUTLINES_ID = "blockOutlines";
    /** Width limits for {@link PvpConfig#blockOutlineWidth}. */
    public static final int BLOCK_OUTLINE_MIN_WIDTH = 1;
    public static final int BLOCK_OUTLINE_MAX_WIDTH = 5;

    /** Category index (into {@link #CATEGORIES}) for a mod id. */
    public static int widgetCategory(String id) {
        return switch (id) {
            case "cpsCounter", "comboCounter", "reachDisplay", "armorStatus", "potionEffects", "saturation",
                 BLOCK_OUTLINES_ID -> 2;
            case "keystrokes", "direction" -> 3;
            case "coordinates", "biome", "timeWeather", "waypoints", "itemInfo" -> 4;
            case "fpsCounter", "memory", "pingDisplay", "serverInfo" -> 5;
            default -> 6;
        };
    }

    /** Vanilla HUD elements the editor can move, scale and hide (in menu order). */
    public static final List<String> VANILLA_IDS = List.of(
            "hotbar", "health", "hunger", "armor", "air", "selectedItem",
            "actionBar", "title", "bossBar", "effects", "scoreboard",
            "chat", "tabList", "subtitles", "xp"
    );

    /** Vanilla element that is listed but not hooked yet (drawn by the contextual bar system). */
    public static boolean isPlannedVanilla(String id) {
        return "xp".equals(id);
    }

    public static boolean isVanillaId(String id) {
        return VANILLA_IDS.contains(id);
    }

    public static final float WIDGET_MIN_SCALE = 0.25f;
    public static final float WIDGET_MAX_SCALE = 3.0f;
    public static final float ELEMENT_MIN_SCALE = 0.25f;
    public static final float ELEMENT_MAX_SCALE = 3.0f;
    public static final float TEXT_MIN_SCALE = 0.5f;
    public static final float TEXT_MAX_SCALE = 2.0f;
    public static final int MAX_BORDER = 4;
    public static final int MAX_RADIUS = 8;
    public static final int MAX_PADDING = 12;

    // ------------------------------------------------------------------
    // Crosshair helpers (unchanged since 0.4.4)
    // ------------------------------------------------------------------

    /** Crosshair grid sides the pixel painter offers (odd so there is always a centre cell). */
    public static final int[] CROSSHAIR_GRIDS = {5, 7, 9, 11, 13, 15};

    public static int normalizeGrid(int grid) {
        // Missing (0 from an older config) falls back to the default 11 x 11 canvas.
        if (grid <= 0) {
            return CROSSHAIR_GRIDS[3];
        }
        int best = CROSSHAIR_GRIDS[3];
        for (int candidate : CROSSHAIR_GRIDS) {
            if (Math.abs(candidate - grid) < Math.abs(best - grid)) {
                best = candidate;
            }
        }
        return best;
    }

    /** Smallest / largest cell size in GUI pixels and the step the size bar snaps to. */
    public static final float CROSSHAIR_MIN_SIZE = 0.25f;
    public static final float CROSSHAIR_MAX_SIZE = 4.0f;
    public static final float CROSSHAIR_SIZE_STEP = 0.25f;

    /** Clamps a cell size to 0.25-4.0 GUI pixels and snaps it to the 0.25 step. */
    public static float clampPixelSize(float pixelSize) {
        if (!Float.isFinite(pixelSize)) {
            return 2.0f;
        }
        float clamped = Math.max(CROSSHAIR_MIN_SIZE, Math.min(CROSSHAIR_MAX_SIZE, pixelSize));
        return Math.round(clamped / CROSSHAIR_SIZE_STEP) * CROSSHAIR_SIZE_STEP;
    }

    /** Size bar progress (0..1) for a cell size. */
    public static float pixelSizeProgress(float pixelSize) {
        float size = clampPixelSize(pixelSize);
        return (size - CROSSHAIR_MIN_SIZE) / (CROSSHAIR_MAX_SIZE - CROSSHAIR_MIN_SIZE);
    }

    /** Cell size for a size bar progress (0..1). */
    public static float pixelSizeFromProgress(float progress) {
        float p = Math.max(0.0f, Math.min(1.0f, progress));
        return clampPixelSize(CROSSHAIR_MIN_SIZE + p * (CROSSHAIR_MAX_SIZE - CROSSHAIR_MIN_SIZE));
    }

    /** Relative size shown next to the size bar, e.g. "x0.25", "x1", "x2.5". */
    public static String formatPixelSize(float pixelSize) {
        float size = clampPixelSize(pixelSize);
        if (Math.abs(size - Math.round(size)) < 0.001f) {
            return "x" + Math.round(size);
        }
        String text = String.format(java.util.Locale.ROOT, "%.2f", size);
        while (text.endsWith("0")) {
            text = text.substring(0, text.length() - 1);
        }
        if (text.endsWith(".")) {
            text = text.substring(0, text.length() - 1);
        }
        return "x" + text;
    }

    /** The default crosshair (11 x 11): a gapped cross with a centre dot. */
    public static List<String> defaultCrosshairPattern() {
        return defaultCrosshairPattern(11);
    }

    /** Classic gapped cross with a centre dot, generated for any odd grid side. */
    public static List<String> defaultCrosshairPattern(int grid) {
        int g = normalizeGrid(grid);
        int c = g / 2;
        int gap = g >= 9 ? 2 : 1;
        int armLen = Math.max(1, c - gap);
        List<String> rows = new ArrayList<>();
        for (int r = 0; r < g; r++) {
            char[] row = new char[g];
            java.util.Arrays.fill(row, '.');
            if (r == c) {
                for (int i = 0; i < armLen; i++) {
                    row[i] = '#';
                    row[g - 1 - i] = '#';
                }
                row[c] = '#';
            } else if (r < c - gap || r > c + gap) {
                row[c] = '#';
            }
            rows.add(new String(row));
        }
        return rows;
    }

    /** Names of the prepared crosshairs shown in the crosshair editor (11 x 11 art). */
    public static final String[] CROSSHAIR_PRESET_NAMES = {
            "Classic", "Cross", "Dot", "Circle", "Diamond", "X", "T"
    };

    /** Prepared 11 x 11 crosshair art for preset {@code index}. */
    public static List<String> crosshairPreset(int index) {
        return switch (index) {
            case 0 -> defaultCrosshairPattern(11);
            case 1 -> new ArrayList<>(List.of(
                    ".....#.....",
                    ".....#.....",
                    ".....#.....",
                    ".....#.....",
                    ".....#.....",
                    "###########",
                    ".....#.....",
                    ".....#.....",
                    ".....#.....",
                    ".....#.....",
                    ".....#....."
            ));
            case 2 -> new ArrayList<>(List.of(
                    "...........",
                    "...........",
                    "...........",
                    "...........",
                    "...........",
                    ".....#.....",
                    "...........",
                    "...........",
                    "...........",
                    "...........",
                    "..........."
            ));
            case 3 -> new ArrayList<>(List.of(
                    "...#####...",
                    "..#.....#..",
                    ".#.......#.",
                    "#.........#",
                    "#.........#",
                    "#.........#",
                    "#.........#",
                    "#.........#",
                    ".#.......#.",
                    "..#.....#..",
                    "...#####..."
            ));
            case 4 -> new ArrayList<>(List.of(
                    ".....#.....",
                    "....#.#....",
                    "...#...#...",
                    "..#.....#..",
                    ".#.......#.",
                    "#.........#",
                    ".#.......#.",
                    "..#.....#..",
                    "...#...#...",
                    "....#.#....",
                    ".....#....."
            ));
            case 5 -> new ArrayList<>(List.of(
                    "#.........#",
                    ".#.......#.",
                    "..#.....#..",
                    "...#...#...",
                    "....#.#....",
                    ".....#.....",
                    "....#.#....",
                    "...#...#...",
                    "..#.....#..",
                    ".#.......#.",
                    "#.........#"
            ));
            default -> new ArrayList<>(List.of(
                    "###########",
                    ".....#.....",
                    ".....#.....",
                    ".....#.....",
                    ".....#.....",
                    ".....#.....",
                    ".....#.....",
                    ".....#.....",
                    ".....#.....",
                    ".....#.....",
                    ".....#....."
            ));
        };
    }

    /** Returns a valid square pattern of {@code grid} rows, never null. */
    public static List<String> normalizePattern(List<String> pattern, int grid) {
        if (pattern == null || pattern.isEmpty()) {
            return defaultCrosshairPattern(grid);
        }
        boolean valid = pattern.size() == grid;
        if (valid) {
            for (String row : pattern) {
                if (row == null || row.length() != grid || !row.matches("[#.]+")) {
                    valid = false;
                    break;
                }
            }
        }
        if (valid) {
            return new ArrayList<>(pattern);
        }
        // Try to fit whatever valid rows exist into the requested grid, centred.
        List<String> fitted = new ArrayList<>();
        for (int r = 0; r < grid; r++) {
            fitted.add(".".repeat(grid));
        }
        int rows = Math.min(pattern.size(), grid);
        for (int r = 0; r < rows; r++) {
            String row = pattern.get(r);
            if (row == null) {
                continue;
            }
            StringBuilder sb = new StringBuilder(fitted.get(r));
            int cols = Math.min(row.length(), grid);
            for (int c = 0; c < cols; c++) {
                if (row.charAt(c) == '#') {
                    sb.setCharAt(c, '#');
                }
            }
            fitted.set(r, sb.toString());
        }
        return fitted;
    }

    // ------------------------------------------------------------------
    // Persistence
    // ------------------------------------------------------------------

    public static Path configPath() {
        return FabricLoader.getInstance().getConfigDir().resolve("aetheris-client.json");
    }

    public static ClientConfig load() {
        Path configPath = configPath();
        ClientConfig config = new ClientConfig();
        if (Files.isRegularFile(configPath)) {
            try {
                ClientConfig parsed = GSON.fromJson(Files.readString(configPath), ClientConfig.class);
                if (parsed != null) {
                    config = parsed;
                }
            } catch (IOException | RuntimeException ignored) {
                // Fall back to defaults on a malformed or unreadable config file.
            }
        }
        config.ensureDefaults();
        return config;
    }

    /**
     * Parses a config JSON string (used by the in-game Paste config button). Returns null when
     * the text is not a valid Aetheris config.
     */
    public static ClientConfig fromJson(String json) {
        if (json == null || json.isBlank()) {
            return null;
        }
        try {
            ClientConfig parsed = GSON.fromJson(json, ClientConfig.class);
            if (parsed == null) {
                return null;
            }
            parsed.ensureDefaults();
            return parsed;
        } catch (RuntimeException e) {
            return null;
        }
    }

    /** Pretty-printed JSON of this config (used by the in-game Copy config button). */
    public String toJson() {
        ensureDefaults();
        return GSON.toJson(this);
    }

    /**
     * Persists the config to {@code config/aetheris-client.json} (pretty-printed). Writes a
     * temp file first and moves it over the real file so a crash can never leave a
     * half-written config behind.
     */
    public static boolean save(ClientConfig config) {
        if (config == null) {
            return false;
        }
        try {
            config.ensureDefaults();
            Path path = configPath();
            Files.createDirectories(path.getParent());
            Path tmp = path.resolveSibling("aetheris-client.json.tmp");
            Files.writeString(tmp, GSON.toJson(config));
            try {
                Files.move(tmp, path, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
            } catch (AtomicMoveNotSupportedException ignored) {
                Files.move(tmp, path, StandardCopyOption.REPLACE_EXISTING);
            }
            return true;
        } catch (IOException | RuntimeException e) {
            return false;
        }
    }

    /** Deep copy used as the editable draft while the in-game menu is open. */
    public ClientConfig copy() {
        ClientConfig copy = GSON.fromJson(GSON.toJson(this), ClientConfig.class);
        if (copy == null) {
            copy = new ClientConfig();
        }
        copy.ensureDefaults();
        return copy;
    }

    // ------------------------------------------------------------------
    // Profiles
    // ------------------------------------------------------------------

    /**
     * Lower-case address of the server the player is on, without the port. Empty for
     * singleplayer or when not connected; empty never matches a server profile.
     */
    public static String currentServerKey() {
        try {
            Minecraft mc = Minecraft.getInstance();
            if (mc == null || mc.hasSingleplayerServer()) {
                return "";
            }
            ServerData server = mc.getCurrentServer();
            if (server == null || server.ip == null) {
                return "";
            }
            return normalizeServer(server.ip);
        } catch (RuntimeException e) {
            return "";
        }
    }

    public static String normalizeServer(String address) {
        if (address == null) {
            return "";
        }
        String key = address.trim().toLowerCase(Locale.ROOT);
        int colon = key.indexOf(':');
        if (colon > 0 && key.indexOf(':', colon + 1) < 0) {
            key = key.substring(0, colon); // strip a ":port" suffix (leave IPv6 literals alone)
        }
        return key;
    }

    /** True when the server address pattern matches the connected server. */
    public static boolean matchesServer(String pattern, String serverKey) {
        if (pattern == null || serverKey == null) {
            return false;
        }
        String p = pattern.trim().toLowerCase(Locale.ROOT);
        String key = serverKey.trim().toLowerCase(Locale.ROOT);
        return !p.isEmpty() && !key.isEmpty() && (key.equals(p) || key.contains(p));
    }

    public HudProfile defaultProfile() {
        return profiles.get(0);
    }

    public HudProfile profileById(String id) {
        if (id == null || id.isEmpty()) {
            return null;
        }
        for (HudProfile profile : profiles) {
            if (profile != null && id.equals(profile.id)) {
                return profile;
            }
        }
        return null;
    }

    /**
     * Profile in effect for {@code serverKey}: the manually pinned profile when one is set,
     * otherwise the first server profile whose address pattern matches, otherwise the default.
     */
    public HudProfile profileFor(String serverKey) {
        if (profiles == null || profiles.isEmpty()) {
            ensureDefaults();
        }
        if (activeProfile != null && !activeProfile.isEmpty()) {
            HudProfile pinned = profileById(activeProfile);
            if (pinned != null) {
                return pinned;
            }
        }
        if (serverKey != null && !serverKey.isEmpty()) {
            for (HudProfile profile : profiles) {
                if (profile != null && matchesServer(profile.server, serverKey)) {
                    return profile;
                }
            }
        }
        return profiles.get(0);
    }

    /** Resolves the profile the same way the live HUD does (uses the current server). */
    public HudProfile profileForCurrentServer() {
        return profileFor(currentServerKey());
    }

    /**
     * Layout of a vanilla HUD element in the profile in effect for the current server.
     * Used by the Mixins ({@code VanillaHud.begin/end}) on every frame.
     */
    public VanillaElement elementFor(String id) {
        HudProfile profile = profileForCurrentServer();
        return profile == null ? null : profile.element(id);
    }

    /** Id for a new profile that is not in use yet. */
    public String nextProfileId() {
        for (int n = 1; n < 10000; n++) {
            String candidate = "p" + n;
            if (profileById(candidate) == null) {
                return candidate;
            }
        }
        return "p" + System.nanoTime();
    }

    // ------------------------------------------------------------------
    // Defaults and sanitising
    // ------------------------------------------------------------------

    /** Fills in any missing sections so older or hand-edited JSON files never crash the HUD. */
    public void ensureDefaults() {
        int loadedSchema = schemaVersion;
        schemaVersion = SCHEMA_VERSION;
        if (pvp == null) pvp = new PvpConfig();
        if (pvp.crosshairColor == null || pvp.crosshairColor.isBlank()) pvp.crosshairColor = "#ffffff";
        pvp.crosshairGrid = normalizeGrid(pvp.crosshairGrid);
        if (!(pvp.crosshairPixelSize > 0.0f)) pvp.crosshairPixelSize = 2.0f; // missing in older configs
        pvp.crosshairPixelSize = clampPixelSize(pvp.crosshairPixelSize);
        pvp.crosshairPattern = normalizePattern(pvp.crosshairPattern, pvp.crosshairGrid);
        pvp.blockOutlineColor = normalizeHex(pvp.blockOutlineColor, "#ffffff");
        pvp.blockOutlineWidth = Math.max(BLOCK_OUTLINE_MIN_WIDTH,
                Math.min(BLOCK_OUTLINE_MAX_WIDTH, pvp.blockOutlineWidth));
        if (survival == null) survival = new SurvivalConfig();
        if (survival.waypoints == null) survival.waypoints = new ArrayList<>();
        survival.waypoints.removeIf(waypoint -> waypoint == null);
        survival.zoomFovMultiplier = snapRange(survival.zoomFovMultiplier, 0.10f, 1.00f, 0.25f);
        if (keybinds == null) keybinds = new Keybinds();
        if (keybinds.menu < 0) keybinds.menu = InputConstants.KEY_RSHIFT;
        if (keybinds.zoom < 0) keybinds.zoom = InputConstants.KEY_C;
        if (keybinds.freelook < 0) keybinds.freelook = InputConstants.KEY_LALT;
        if (keybinds.toggleHud < -1) keybinds.toggleHud = -1;

        // Profiles: create the default profile (migrating schema 1 legacy maps when present).
        if (profiles == null) {
            profiles = new ArrayList<>();
        }
        profiles.removeIf(profile -> profile == null);
        if (profiles.isEmpty()) {
            HudProfile first = new HudProfile();
            first.id = "default";
            first.name = "Default";
            first.server = "";
            if (widgets != null) {
                first.widgets.putAll(widgets);
            }
            if (vanilla != null) {
                first.vanilla.putAll(vanilla);
            }
            profiles.add(first);
        } else if (widgets != null || vanilla != null) {
            HudProfile first = profiles.get(0);
            if (first.widgets == null) first.widgets = new LinkedHashMap<>();
            if (first.vanilla == null) first.vanilla = new LinkedHashMap<>();
            if (widgets != null) {
                for (Map.Entry<String, HudWidget> e : widgets.entrySet()) {
                    if (e.getKey() != null && e.getValue() != null) {
                        first.widgets.putIfAbsent(e.getKey(), e.getValue());
                    }
                }
            }
            if (vanilla != null) {
                for (Map.Entry<String, VanillaElement> e : vanilla.entrySet()) {
                    if (e.getKey() != null && e.getValue() != null) {
                        first.vanilla.putIfAbsent(e.getKey(), e.getValue());
                    }
                }
            }
        }
        widgets = null;
        vanilla = null;

        List<String> usedIds = new ArrayList<>();
        for (int index = 0; index < profiles.size(); index++) {
            HudProfile profile = profiles.get(index);
            if (profile.widgets == null) profile.widgets = new LinkedHashMap<>();
            if (profile.vanilla == null) profile.vanilla = new LinkedHashMap<>();
            if (profile.server == null) profile.server = "";
            profile.server = profile.server.trim();
            if (profile.name == null || profile.name.isBlank()) {
                profile.name = index == 0 ? "Default" : "Profile " + (index + 1);
            }
            if (profile.id == null || profile.id.isBlank() || usedIds.contains(profile.id)) {
                String id = "p" + (index == 0 ? "0" : index);
                int n = index;
                while (usedIds.contains(id)) {
                    n++;
                    id = "p" + n;
                }
                profile.id = id;
            }
            usedIds.add(profile.id);

            // Sanitise existing widget entries.
            profile.widgets.entrySet().removeIf(e -> e.getKey() == null || e.getValue() == null);
            for (HudWidget widget : profile.widgets.values()) {
                // Schema 3: softer, rounded-by-default widget corners. Configs saved before this
                // version still hold the old square 0-4 px defaults, so lift them to 6 once.
                if (loadedSchema < 3 && widget.cornerRadius <= 4) {
                    widget.cornerRadius = 6;
                }
                // Schema 4: a black backdrop now means solid black. Older configs saved black
                // with the default 45% opacity, which looked grey over the world, so make it
                // fully opaque once (Opacity can still be lowered by hand afterwards).
                if (loadedSchema < 4 && "#000000".equals(widget.backgroundColor)
                        && widget.backgroundOpacity < 1.0f) {
                    widget.backgroundOpacity = 1.0f;
                }
                sanitizeWidget(widget);
            }
            // Fill missing widget ids with their defaults, then keep only known ids in menu order.
            Map<String, HudWidget> orderedWidgets = new LinkedHashMap<>();
            for (String id : WIDGET_IDS) {
                HudWidget widget = profile.widgets.get(id);
                if (widget == null) {
                    widget = new HudWidget();
                    applyWidgetDefaults(widget, id);
                }
                orderedWidgets.put(id, widget);
            }
            profile.widgets = orderedWidgets;

            profile.vanilla.entrySet().removeIf(e -> e.getKey() == null || e.getValue() == null);
            for (VanillaElement element : profile.vanilla.values()) {
                sanitizeElement(element);
            }
            Map<String, VanillaElement> orderedVanilla = new LinkedHashMap<>();
            for (String id : VANILLA_IDS) {
                VanillaElement element = profile.vanilla.get(id);
                if (element == null) {
                    element = new VanillaElement();
                }
                orderedVanilla.put(id, element);
            }
            profile.vanilla = orderedVanilla;
        }
        if (activeProfile == null) activeProfile = "";
        if (!activeProfile.isEmpty() && profileById(activeProfile) == null) {
            activeProfile = "";
        }
    }

    /** Sanitises one module's layout and style values to the ranges the UI offers. */
    public static void sanitizeWidget(HudWidget w) {
        if (w.textColor == null || w.textColor.isBlank()) w.textColor = "#ffffff";
        w.textColor = normalizeHex(w.textColor, "#ffffff");
        if (w.backgroundColor == null || w.backgroundColor.isBlank()) w.backgroundColor = "#0b0d12";
        w.backgroundColor = normalizeHex(w.backgroundColor, "#0b0d12");
        if (w.borderColor == null || w.borderColor.isBlank()) w.borderColor = "#ffffff";
        w.borderColor = normalizeHex(w.borderColor, "#ffffff");
        if (!Float.isFinite(w.x)) w.x = 12.0f;
        if (!Float.isFinite(w.y)) w.y = 12.0f;
        if (!Float.isFinite(w.scale) || w.scale <= 0.0f) w.scale = 1.0f;
        w.scale = Math.max(WIDGET_MIN_SCALE, Math.min(WIDGET_MAX_SCALE, w.scale));
        if (!Float.isFinite(w.backgroundOpacity)) w.backgroundOpacity = 0.45f;
        w.backgroundOpacity = Math.max(0.0f, Math.min(1.0f, w.backgroundOpacity));
        if (!Float.isFinite(w.textScale) || w.textScale <= 0.0f) w.textScale = 1.0f;
        w.textScale = Math.max(TEXT_MIN_SCALE, Math.min(TEXT_MAX_SCALE, w.textScale));
        w.borderThickness = Math.max(0, Math.min(MAX_BORDER, w.borderThickness));
        w.cornerRadius = Math.max(0, Math.min(MAX_RADIUS, w.cornerRadius));
        w.padding = Math.max(0, Math.min(MAX_PADDING, w.padding));
        if (w.showBackground == null) w.showBackground = true;
        if (w.textShadow == null) w.textShadow = true;
        if (w.showAddress == null) w.showAddress = true;
        if (w.showPing == null) w.showPing = true;
        if (w.showPlayers == null) w.showPlayers = true;
        if (w.keystrokesMouse == null) w.keystrokesMouse = true;
        if (w.keystrokesSpace == null) w.keystrokesSpace = false;
        if (w.pressColor == null || w.pressColor.isBlank()) w.pressColor = "#3d7bff";
        w.pressColor = normalizeHex(w.pressColor, "#3d7bff");
        if (w.keyColor == null || w.keyColor.isBlank()) w.keyColor = "#161d2e";
        w.keyColor = normalizeHex(w.keyColor, "#161d2e");
        String align = w.textAlign == null ? "" : w.textAlign.trim().toLowerCase(Locale.ROOT);
        w.textAlign = align.equals("center") || align.equals("right") ? align : "left";
        if (w.showLabel == null) w.showLabel = true;
        if (w.showDecimals == null) w.showDecimals = false;
        if (w.showAxis == null) w.showAxis = true;
        if (w.showYaw == null) w.showYaw = false;
        if (w.showDurability == null) w.showDurability = true;
        if (w.showPercent == null) w.showPercent = true;
        if (w.showCount == null) w.showCount = true;
        if (w.showDistance == null) w.showDistance = true;
        if (w.showCoordinates == null) w.showCoordinates = true;
        if (w.showTimers == null) w.showTimers = true;
        if (w.clockSeconds == null) w.clockSeconds = false;
        if (w.clock24h == null) w.clock24h = true;
        if (w.time24h == null) w.time24h = true;
        if (w.showDate == null) w.showDate = true;
        if (w.multiLineCoords == null) w.multiLineCoords = true;
        if (w.showItemIcon == null) w.showItemIcon = true;
        if (w.showEffectIcon == null) w.showEffectIcon = true;
    }

    /** Sanitises one vanilla element's layout values. */
    public static void sanitizeElement(VanillaElement el) {
        if (!Float.isFinite(el.offsetX)) el.offsetX = 0.0f;
        if (!Float.isFinite(el.offsetY)) el.offsetY = 0.0f;
        if (!Float.isFinite(el.scale) || el.scale <= 0.0f) el.scale = 1.0f;
        el.scale = Math.max(ELEMENT_MIN_SCALE, Math.min(ELEMENT_MAX_SCALE, el.scale));
    }

    /** Default position / enabled state for a module that is missing from a config. */
    private static void applyWidgetDefaults(HudWidget w, String id) {
        w.enabled = DEFAULT_ENABLED.contains(id);
        switch (id) {
            case "keystrokes" -> { w.x = 8.0f; w.y = 8.0f; }
            case "coordinates" -> { w.x = 8.0f; w.y = 92.0f; }
            case "fpsCounter" -> { w.x = 88.0f; w.y = 8.0f; }
            case "cpsCounter" -> { w.x = 88.0f; w.y = 32.0f; }
            case "pingDisplay" -> { w.x = 176.0f; w.y = 8.0f; }
            case "clock" -> { w.x = 176.0f; w.y = 32.0f; }
            case "potionEffects" -> { w.x = 8.0f; w.y = 152.0f; }
            case "armorStatus" -> { w.x = 8.0f; w.y = 212.0f; }
            case "serverInfo" -> { w.x = 250.0f; w.y = 8.0f; }
            case "comboCounter" -> { w.x = 88.0f; w.y = 56.0f; }
            case "reachDisplay" -> { w.x = 88.0f; w.y = 80.0f; }
            case "timeWeather" -> { w.x = 176.0f; w.y = 66.0f; }
            case "itemInfo" -> { w.x = 176.0f; w.y = 90.0f; }
            case "waypoints" -> { w.x = 250.0f; w.y = 66.0f; }
            case "memory" -> { w.x = 250.0f; w.y = 120.0f; }
            case "sessionTime" -> { w.x = 250.0f; w.y = 144.0f; }
            case "direction" -> { w.x = 176.0f; w.y = 120.0f; }
            case "biome" -> { w.x = 176.0f; w.y = 144.0f; }
            case "saturation" -> { w.x = 176.0f; w.y = 168.0f; }
            default -> { w.x = 8.0f; w.y = 250.0f; }
        }
    }

    /** Converts "f55" / "#FF55AA" into "#rrggbb", or returns the fallback when unparsable. */
    public static String normalizeHex(String hex, String fallback) {
        if (hex == null) {
            return fallback;
        }
        String clean = hex.trim();
        if (clean.startsWith("#")) {
            clean = clean.substring(1);
        }
        if (clean.length() != 6) {
            return fallback;
        }
        try {
            Integer.parseInt(clean, 16);
        } catch (NumberFormatException e) {
            return fallback;
        }
        return "#" + clean.toLowerCase(Locale.ROOT);
    }

    private static float snapRange(float value, float min, float max, float fallback) {
        if (!Float.isFinite(value)) {
            return fallback;
        }
        float clamped = Math.max(min, Math.min(max, value));
        return Math.round(clamped * 100.0f) / 100.0f;
    }
}
