package dev.aetheris.client.mixin;

import dev.aetheris.client.hud.VanillaHud;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.components.SubtitleOverlay;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Lets the Aetheris config hide, move and scale the vanilla sound subtitles overlay. */
@Mixin(SubtitleOverlay.class)
public abstract class SubtitleOverlayMixin {
    @Inject(method = "extractRenderState", at = @At("HEAD"), cancellable = true)
    private void aetheris$subtitlesHead(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "subtitles")) {
            ci.cancel();
        }
    }

    @Inject(method = "extractRenderState", at = @At("RETURN"))
    private void aetheris$subtitlesReturn(GuiGraphicsExtractor extractor, CallbackInfo ci) {
        VanillaHud.end(extractor, "subtitles");
    }
}
