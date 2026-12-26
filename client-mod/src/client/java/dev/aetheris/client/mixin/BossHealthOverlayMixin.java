package dev.aetheris.client.mixin;

import dev.aetheris.client.hud.VanillaHud;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.components.BossHealthOverlay;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Lets the Aetheris config hide, move and scale the vanilla boss bar overlay. */
@Mixin(BossHealthOverlay.class)
public abstract class BossHealthOverlayMixin {
    @Inject(method = "extractRenderState", at = @At("HEAD"), cancellable = true)
    private void aetheris$bossBarHead(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "bossBar")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractRenderState", at = @At("RETURN"))
    private void aetheris$bossBarReturn(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        VanillaHud.end(extractor, "bossBar");
    }
}
