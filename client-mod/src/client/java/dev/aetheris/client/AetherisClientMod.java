package dev.aetheris.client;

import com.mojang.blaze3d.platform.InputConstants;
import dev.aetheris.client.config.ClientConfig;
import dev.aetheris.client.gui.AetherisMenuScreen;
import dev.aetheris.client.hud.HudRenderer;
import dev.aetheris.client.hud.ServerPing;
import dev.aetheris.client.render.BlockOutlineRenderer;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.keymapping.v1.KeyMappingHelper;
import net.fabricmc.fabric.api.client.rendering.v1.hud.HudElementRegistry;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.LivingEntity;

import java.util.ArrayDeque;
import java.util.Deque;

/**
 * Client entrypoint for the Aetheris companion mod (Minecraft 26.4.1, Fabric).
 *
 * <p>All gameplay modules are strictly client-side and server-compliant: they only
 * render local HUD information or react to the player's own input/options.</p>
 */
public final class AetherisClientMod implements ClientModInitializer {
    private static final String NAMESPACE = "aetheris-client";
    private static final Identifier HUD_ID = Identifier.fromNamespaceAndPath(NAMESPACE, "hud");

    private static ClientConfig config = new ClientConfig();
    private static final Deque<Long> LEFT_CLICKS = new ArrayDeque<>();
    private static final Deque<Long> RIGHT_CLICKS = new ArrayDeque<>();
    private static boolean wasAttackDown = false;
    private static boolean wasUseDown = false;
    private static boolean wasSneakDown = false;
    private static boolean toggledSneak = false;
    private static boolean sneakForced = false;
    private static int combo = 0;
    private static long lastComboHit = 0L;
    private static double reachDistance = 0.0;
    private static KeyMapping zoomKey;
    private static KeyMapping freelookKey;
    private static KeyMapping menuKey;
    private static KeyMapping toggleHudKey;
    /** Key codes currently applied to the KeyMappings (to notice edits made in the menu). */
    private static int appliedMenuKey = Integer.MIN_VALUE;
    private static int appliedZoomKey = Integer.MIN_VALUE;
    private static int appliedFreelookKey = Integer.MIN_VALUE;
    private static int appliedToggleHudKey = Integer.MIN_VALUE;
    /** Wall-clock start of this game session (used by the Session Time module). */
    private static final long SESSION_START_MILLIS = System.currentTimeMillis();

    private static boolean fullbrightApplied = false;
    private static double savedGamma = 0.5;
    private static boolean zoomActive = false;
    private static int savedFov = 70;

    @Override
    public void onInitializeClient() {
        config = ClientConfig.load();

        KeyMapping.Category category = KeyMapping.Category.register(
                Identifier.fromNamespaceAndPath(NAMESPACE, "general")
        );
        zoomKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
                "key.aetheris.zoom",
                InputConstants.Type.KEYBOARD,
                config.keybinds.zoom,
                category
        ));
        freelookKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
                "key.aetheris.freelook",
                InputConstants.Type.KEYBOARD,
                config.keybinds.freelook,
                category
        ));
        // Right Shift (or the key chosen in Settings) opens the in-game Lunar-style Aetheris menu.
        menuKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
                "key.aetheris.menu",
                InputConstants.Type.KEYBOARD,
                config.keybinds.menu,
                category
        ));
        toggleHudKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
                "key.aetheris.toggle_hud",
                InputConstants.Type.KEYBOARD,
                config.keybinds.toggleHud < 0 ? InputConstants.UNKNOWN.getValue() : config.keybinds.toggleHud,
                category
        ));
        appliedMenuKey = config.keybinds.menu;
        appliedZoomKey = config.keybinds.zoom;
        appliedFreelookKey = config.keybinds.freelook;
        appliedToggleHudKey = config.keybinds.toggleHud;

        // Renders after every vanilla HUD element so the Aetheris widgets sit on top.
        HudElementRegistry.addLast(HUD_ID, HudRenderer.INSTANCE);
        BlockOutlineRenderer.register();
        ClientTickEvents.END_CLIENT_TICK.register(AetherisClientMod::onTick);
    }

    /** Re-applies the KeyMappings when the key codes in the config changed (Settings tab). */
    private static void syncKeybinds() {
        ClientConfig.Keybinds kb = config.keybinds;
        if (kb == null) {
            return;
        }
        if (menuKey != null && kb.menu != appliedMenuKey) {
            menuKey.setKey(InputConstants.Type.KEYBOARD.getOrCreate(kb.menu));
            appliedMenuKey = kb.menu;
        }
        if (zoomKey != null && kb.zoom != appliedZoomKey) {
            zoomKey.setKey(InputConstants.Type.KEYBOARD.getOrCreate(kb.zoom));
            appliedZoomKey = kb.zoom;
        }
        if (freelookKey != null && kb.freelook != appliedFreelookKey) {
            freelookKey.setKey(InputConstants.Type.KEYBOARD.getOrCreate(kb.freelook));
            appliedFreelookKey = kb.freelook;
        }
        if (toggleHudKey != null && kb.toggleHud != appliedToggleHudKey) {
            InputConstants.Key key = kb.toggleHud < 0
                    ? InputConstants.UNKNOWN
                    : InputConstants.Type.KEYBOARD.getOrCreate(kb.toggleHud);
            toggleHudKey.setKey(key);
            appliedToggleHudKey = kb.toggleHud;
        }
    }

    private static void onTick(Minecraft client) {
        syncKeybinds();
        // Real ping and player count for the HUD widgets (asynchronous Server List Ping query;
        // clears itself when the player disconnects or switches servers).
        ServerPing.tick(client);
        if (client.player == null || client.options == null) {
            restoreTransientOptions(client);
            return;
        }
        // Toggle-HUD key (unbound by default): flips the master switch and saves the config.
        if (toggleHudKey != null && client.gui.screen() == null) {
            boolean toggle = false;
            while (toggleHudKey.consumeClick()) {
                toggle = true;
            }
            if (toggle) {
                ClientConfig next = config.copy();
                next.enabled = !next.enabled;
                applyConfig(next);
            }
        }
        // Menu key opens the in-game menu while playing (no other screen open). Use the
        // normal gui.setScreen path instead of setScreenAndShow: the latter force-renders a
        // frame from inside the tick handler, which breaks mods that hook frame rendering.
        if (menuKey != null && client.gui.screen() == null) {
            boolean open = false;
            while (menuKey.consumeClick()) {
                open = true;
            }
            if (open) {
                client.gui.setScreen(new AetherisMenuScreen());
            }
        }
        if (client.gui.screen() != null) {
            // Chat, inventory, pause or the Aetheris menu is open: pause gameplay modules and
            // release transient FOV/gamma changes so typing and clicking behave like vanilla.
            restoreTransientOptions(client);
            return;
        }
        if (!config.enabled) {
            restoreTransientOptions(client);
            return;
        }
        LocalPlayer player = client.player;

        // --- PvP: Toggle sprint ---
        if (config.pvp.toggleSprint && player.zza > 0 && !player.isShiftKeyDown()) {
            player.setSprinting(true);
        }

        // --- PvP: Toggle sneak (latch on sneak key press instead of holding) ---
        boolean sneakDown = client.options.keyShift.isDown();
        if (config.pvp.toggleSneak) {
            if (sneakDown && !wasSneakDown) {
                toggledSneak = !toggledSneak;
            }
            if (toggledSneak != sneakForced) {
                player.setShiftKeyDown(toggledSneak);
                sneakForced = toggledSneak;
            }
        } else {
            if (sneakForced) {
                player.setShiftKeyDown(sneakDown);
                sneakForced = false;
            }
            toggledSneak = false;
        }
        wasSneakDown = sneakDown;

        // --- Click / combo / reach tracking ---
        long now = System.currentTimeMillis();
        boolean attackDown = client.options.keyAttack.isDown();
        boolean useDown = client.options.keyUse.isDown();
        if (attackDown && !wasAttackDown) {
            LEFT_CLICKS.addLast(now);
            if (client.crosshairPickEntity instanceof LivingEntity target
                    && player.distanceTo(target) <= 4.0) {
                if (now - lastComboHit > 3000L) {
                    combo = 0;
                }
                combo++;
                lastComboHit = now;
            }
        }
        if (useDown && !wasUseDown) {
            RIGHT_CLICKS.addLast(now);
        }
        wasAttackDown = attackDown;
        wasUseDown = useDown;
        pruneClicks(LEFT_CLICKS, now);
        pruneClicks(RIGHT_CLICKS, now);
        if (now - lastComboHit > 3000L) {
            combo = 0;
        }
        if (client.crosshairPickEntity != null
                && player.distanceTo(client.crosshairPickEntity) <= 6.0) {
            reachDistance = player.distanceTo(client.crosshairPickEntity);
        } else {
            reachDistance = 0.0;
        }

        // --- Survival: Zoom (hold key to narrow FOV) ---
        boolean wantZoom = config.survival.zoomEnabled && zoomKey != null && zoomKey.isDown();
        if (wantZoom && !zoomActive) {
            savedFov = client.options.fov().get();
            int targetFov = Math.max(10, Math.round(savedFov * config.survival.zoomFovMultiplier));
            client.options.fov().set(targetFov);
            zoomActive = true;
        } else if (!wantZoom && zoomActive) {
            client.options.fov().set(savedFov);
            zoomActive = false;
        }

        // --- Survival: Fullbright (restore the player's saved gamma when disabled) ---
        if (config.survival.fullbright) {
            if (!fullbrightApplied) {
                savedGamma = client.options.gamma().get();
                // Gamma's option validator may reject or clamp values above 1.0. Apply once,
                // read the effective value back, and fall back to max vanilla brightness (1.0).
                client.options.gamma().set(10.0);
                if (client.options.gamma().get() < 10.0) {
                    client.options.gamma().set(1.0);
                }
                fullbrightApplied = true;
            }
        } else if (fullbrightApplied) {
            client.options.gamma().set(savedGamma);
            fullbrightApplied = false;
        }
    }

    private static void restoreTransientOptions(Minecraft client) {
        if (client.options == null) {
            return;
        }
        if (fullbrightApplied) {
            client.options.gamma().set(savedGamma);
            fullbrightApplied = false;
        }
        if (zoomActive) {
            client.options.fov().set(savedFov);
            zoomActive = false;
        }
    }

    private static void pruneClicks(Deque<Long> deque, long now) {
        while (!deque.isEmpty() && now - deque.peekFirst() > 1000L) {
            deque.removeFirst();
        }
    }

    public static ClientConfig getConfig() {
        return config;
    }

    public static void setConfig(ClientConfig next) {
        if (next != null) {
            config = next;
        }
    }

    /**
     * Applies a config edited in the in-game menu and writes it to
     * {@code config/aetheris-client.json}. Returns false and keeps the previous config
     * when the file cannot be written.
     */
    public static boolean applyConfig(ClientConfig next) {
        if (next == null || !ClientConfig.save(next)) {
            return false;
        }
        config = next;
        return true;
    }

    public static int getLeftCps() {
        return LEFT_CLICKS.size();
    }

    public static int getRightCps() {
        return RIGHT_CLICKS.size();
    }

    public static int getCombo() {
        return combo;
    }

    public static double getReachDistance() {
        return reachDistance;
    }

    public static boolean isZoomHeld() {
        return zoomKey != null && zoomKey.isDown();
    }

    public static boolean isFreelookHeld() {
        return freelookKey != null && freelookKey.isDown();
    }

    /** Seconds since this game/mod session started. */
    public static long getSessionSeconds() {
        return Math.max(0L, (System.currentTimeMillis() - SESSION_START_MILLIS) / 1000L);
    }

    /** Human-readable name of a key code ("C", "Right Shift", "Unknown"). */
    public static String keyName(int code) {
        if (code < 0) {
            return "Not bound";
        }
        try {
            return InputConstants.Type.KEYBOARD.getOrCreate(code).getDisplayName().getString();
        } catch (RuntimeException e) {
            return "Key " + code;
        }
    }
}
