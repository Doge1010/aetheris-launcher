package dev.aetheris.client.mixin;

import dev.aetheris.client.hud.VanillaHud;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.components.ChatComponent;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Lets the Aetheris config hide, move and scale the vanilla chat HUD. Only the HUD overlay
 * extraction (the public five-argument overload called by {@code Hud.extractChat}) is hooked,
 * so the full chat screen you open with T is untouched.
 */
@Mixin(ChatComponent.class)
public abstract class ChatComponentMixin {
    private static final String EXTRACT_HUD_CHAT =
            "extractRenderState(Lnet/minecraft/client/gui/GuiGraphicsExtractor;Lnet/minecraft/client/gui/Font;"
                    + "ILnet/minecraft/client/gui/components/ChatComponent$DisplayMode;Z)V";

    @Inject(method = EXTRACT_HUD_CHAT, at = @At("HEAD"), cancellable = true)
    private void aetheris$chatHead(
            GuiGraphicsExtractor extractor, Font font, int tickCount, ChatComponent.DisplayMode mode,
            boolean something, CallbackInfo ci) {
        if (VanillaHud.begin(extractor, "chat")) {
            ci.cancel();
        }
    }

    @Inject(method = EXTRACT_HUD_CHAT, at = @At("RETURN"))
    private void aetheris$chatReturn(
            GuiGraphicsExtractor extractor, Font font, int tickCount, ChatComponent.DisplayMode mode,
            boolean something, CallbackInfo ci) {
        VanillaHud.end(extractor, "chat");
    }
}
