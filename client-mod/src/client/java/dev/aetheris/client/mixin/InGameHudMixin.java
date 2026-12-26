package dev.aetheris.client.mixin;

import dev.aetheris.client.AetherisClientMod;
import dev.aetheris.client.config.ClientConfig;
import dev.aetheris.client.hud.VanillaHud;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.GuiPipeline;
import net.minecraft.client.gui.Hud;
import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.player.Player;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.Redirect;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Hooks {@code net.minecraft.client.gui.Hud} so the vanilla HUD elements (hotbar, status bars,
 * selected item name, action bar, title, potion icons and the server scoreboard sidebar) can be
 * hidden, moved and scaled from the Aetheris config. The real vanilla render methods still draw
 * the content; Aetheris only wraps them with a pose transform ({@link VanillaHud#begin} /
 * {@link VanillaHud#end}) or cancels them when the element is hidden.
 *
 * <p>Also hides the vanilla crosshair sprite when the Aetheris custom crosshair is enabled;
 * {@code HudRenderer} then draws the configured crosshair in its place. Only the sprite blit is
 * skipped, not the rest of {@code extractCrosshair}, so the vanilla attack indicator (the attack
 * cooldown bar under the crosshair) still renders.</p>
 */
@Mixin(Hud.class)
public abstract class InGameHudMixin {
    // ------------------------------------------------------------------
    // Crosshair
    // ------------------------------------------------------------------

    /**
     * Skips only the vanilla crosshair sprite (the first {@code blitSprite} in
     * {@code extractCrosshair}) when the Aetheris custom crosshair is enabled. The same vanilla
     * method also draws the attack indicator (the cooldown bar/sword under the crosshair that
     * fills as you swing); cancelling the whole method hid that too, so now the indicator still
     * draws according to the vanilla Attack Indicator option.
     */
    @Redirect(
            method = "extractCrosshair",
            at = @At(
                    value = "INVOKE",
                    target = "Lnet/minecraft/client/gui/GuiGraphicsExtractor;blitSprite(Lnet/minecraft/client/gui/GuiPipeline;Lnet/minecraft/resources/Identifier;IIII)V",
                    ordinal = 0
            )
    )
    private void aetheris$hideVanillaCrosshairSprite(
            GuiGraphicsExtractor extractor,
            GuiPipeline pipeline,
            Identifier sprite,
            int x,
            int y,
            int width,
            int height
    ) {
        ClientConfig config = AetherisClientMod.getConfig();
        if (config.enabled && config.pvp.customCrosshair) {
            return;
        }
        extractor.blitSprite(pipeline, sprite, x, y, width, height);
    }

    // ------------------------------------------------------------------
    // Elements rendered with a single GuiGraphicsExtractor argument
    // ------------------------------------------------------------------

    @Inject(method = "extractItemHotbar", at = @At("HEAD"), cancellable = true)
    private void aetheris$hotbarHead(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "hotbar")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractItemHotbar", at = @At("RETURN"))
    private void aetheris$hotbarReturn(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        VanillaHud.end(extractor, "hotbar");
    }

    @Inject(method = "extractSelectedItemName", at = @At("HEAD"), cancellable = true)
    private void aetheris$selectedItemHead(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "selectedItem")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractSelectedItemName", at = @At("RETURN"))
    private void aetheris$selectedItemReturn(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        VanillaHud.end(extractor, "selectedItem");
    }

    @Inject(method = "extractOverlayMessage", at = @At("HEAD"), cancellable = true)
    private void aetheris$actionBarHead(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "actionBar")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractOverlayMessage", at = @At("RETURN"))
    private void aetheris$actionBarReturn(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        VanillaHud.end(extractor, "actionBar");
    }

    @Inject(method = "extractTitle", at = @At("HEAD"), cancellable = true)
    private void aetheris$titleHead(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "title")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractTitle", at = @At("RETURN"))
    private void aetheris$titleReturn(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        VanillaHud.end(extractor, "title");
    }

    @Inject(method = "extractEffects", at = @At("HEAD"), cancellable = true)
    private void aetheris$effectsHead(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "effects")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractEffects", at = @At("RETURN"))
    private void aetheris$effectsReturn(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        VanillaHud.end(extractor, "effects");
    }

    @Inject(method = "extractScoreboardSidebar", at = @At("HEAD"), cancellable = true)
    private void aetheris$scoreboardHead(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "scoreboard")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractScoreboardSidebar", at = @At("RETURN"))
    private void aetheris$scoreboardReturn(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        VanillaHud.end(extractor, "scoreboard");
    }

    // ------------------------------------------------------------------
    // Status bars: vanilla draws these through helper methods called from
    // extractPlayerHealth. Armor is static, the others are instance methods.
    // ------------------------------------------------------------------

    @Inject(method = "extractArmor", at = @At("HEAD"), cancellable = true)
    private static void aetheris$armorHead(
            GuiGraphicsExtractor extractor, Player player, int x, int y, int rows, int width, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "armor")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractArmor", at = @At("RETURN"))
    private static void aetheris$armorReturn(
            GuiGraphicsExtractor extractor, Player player, int x, int y, int rows, int width, CallbackInfo ci) {
        VanillaHud.end(extractor, "armor");
    }

    @Inject(method = "extractHearts", at = @At("HEAD"), cancellable = true)
    private void aetheris$healthHead(
            GuiGraphicsExtractor extractor, Player player, int x, int y, int rows, int regenHeart,
            float maxHealth, int heartCount, int absorption, int blinking, boolean hardcore, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "health")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractHearts", at = @At("RETURN"))
    private void aetheris$healthReturn(
            GuiGraphicsExtractor extractor, Player player, int x, int y, int rows, int regenHeart,
            float maxHealth, int heartCount, int absorption, int blinking, boolean hardcore, CallbackInfo ci) {
        VanillaHud.end(extractor, "health");
    }

    @Inject(method = "extractFood", at = @At("HEAD"), cancellable = true)
    private void aetheris$hungerHead(
            GuiGraphicsExtractor extractor, Player player, int x, int y, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "hunger")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractFood", at = @At("RETURN"))
    private void aetheris$hungerReturn(
            GuiGraphicsExtractor extractor, Player player, int x, int y, CallbackInfo ci) {
        VanillaHud.end(extractor, "hunger");
    }

    @Inject(method = "extractAirBubbles", at = @At("HEAD"), cancellable = true)
    private void aetheris$airHead(
            GuiGraphicsExtractor extractor, Player player, int x, int y, int count, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "air")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractAirBubbles", at = @At("RETURN"))
    private void aetheris$airReturn(
            GuiGraphicsExtractor extractor, Player player, int x, int y, int count, CallbackInfo ci) {
        VanillaHud.end(extractor, "air");
    }
}
