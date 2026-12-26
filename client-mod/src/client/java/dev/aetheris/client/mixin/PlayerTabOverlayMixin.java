package dev.aetheris.client.mixin;

import dev.aetheris.client.hud.VanillaHud;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.components.PlayerTabOverlay;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Lets the Aetheris config hide, move and scale the vanilla player tab list. */
@Mixin(PlayerTabOverlay.class)
public abstract class PlayerTabOverlayMixin {
    @Inject(method = "extractRenderState", at = @At("HEAD"), cancellable = true)
    private void aetheris$tabListHead(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "tabList")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractRenderState", at = @At("RETURN"))
    private void aetheris$tabListReturn(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        VanillaHud.end(extractor, "tabList");
    }
}
