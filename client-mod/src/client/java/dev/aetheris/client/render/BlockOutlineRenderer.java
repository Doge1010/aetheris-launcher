package dev.aetheris.client.render;

import com.mojang.blaze3d.vertex.PoseStack;
import dev.aetheris.client.AetherisClientMod;
import dev.aetheris.client.config.ClientConfig;
import net.fabricmc.fabric.api.client.rendering.v1.level.LevelRenderEvents;
import net.fabricmc.fabric.api.client.rendering.v1.level.LevelSubmitContext;
import net.minecraft.client.renderer.rendertype.RenderType;
import net.minecraft.client.renderer.rendertype.RenderTypes;
import net.minecraft.client.renderer.state.level.BlockOutlineRenderState;
import net.minecraft.core.BlockPos;
import net.minecraft.world.phys.Vec3;

/**
 * Custom block outline (Mods tab &rarr; Block Outlines).
 *
 * <p>Fabric's {@code BEFORE_BLOCK_OUTLINE} fires right where vanilla submits the target outline.
 * The callback receives the same pose stack and submit-node collector vanilla would use, plus the
 * extracted {@link BlockOutlineRenderState} (block position, shape and translucency). Returning
 * {@code false} cancels vanilla's outline, so this submits its own in the configured colour and
 * thickness; returning {@code true} lets vanilla draw its outline untouched (feature off, or the
 * master HUD switch off).</p>
 *
 * <p>The geometry is submitted the same way vanilla does it: the base pose is translated by
 * {@code blockPos - cameraPos}, the outline shape is submitted with the same render type vanilla
 * picks for regular outlines (depth-biased translucent lines, or the no-depth-write variant when
 * improved transparency is on), and the line width scales vanilla's resolution-aware
 * {@code appropriateLineWidth} (width 2 = vanilla thickness).</p>
 */
public final class BlockOutlineRenderer {
    private BlockOutlineRenderer() {}

    public static void register() {
        LevelRenderEvents.BEFORE_BLOCK_OUTLINE.register(BlockOutlineRenderer::beforeBlockOutline);
    }

    /**
     * @return {@code true} to let vanilla submit its own outline, {@code false} when the custom
     *         outline was submitted instead.
     */
    private static boolean beforeBlockOutline(LevelSubmitContext context, BlockOutlineRenderState state) {
        ClientConfig config = AetherisClientMod.getConfig();
        if (config == null || !config.enabled || config.pvp == null || !config.pvp.blockOutlines
                || state == null || state.shape() == null || state.shape().isEmpty()) {
            return true;
        }
        Vec3 camera = context.levelState().cameraRenderState.pos;
        BlockPos pos = state.pos();
        PoseStack pose = context.poseStack();
        pose.pushPose();
        try {
            pose.translate(pos.getX() - camera.x, pos.getY() - camera.y, pos.getZ() - camera.z);
            context.submitNodeCollector().submitShapeOutline(
                    pose,
                    state.shape(),
                    outlineRenderType(context),
                    colour(config.pvp.blockOutlineColor),
                    lineWidth(context, config.pvp.blockOutlineWidth),
                    state.isTranslucent()
            );
        } finally {
            pose.popPose();
        }
        return false;
    }

    /** Same render type vanilla uses for the regular (non-high-contrast) target outline. */
    private static RenderType outlineRenderType(LevelSubmitContext context) {
        return context.gameRenderer().useImprovedTransparency()
                ? RenderTypes.linesTranslucentNoDepthWrite()
                : RenderTypes.linesTranslucent();
    }

    /**
     * 1 = half the vanilla thickness, 2 = vanilla thickness, up to 5 = 2.5x, always scaled by the
     * window's resolution-aware line width so outlines stay visible on high-resolution screens.
     */
    private static float lineWidth(LevelSubmitContext context, int widthSetting) {
        int clamped = Math.max(
                ClientConfig.BLOCK_OUTLINE_MIN_WIDTH,
                Math.min(ClientConfig.BLOCK_OUTLINE_MAX_WIDTH, widthSetting)
        );
        float base = context.gameRenderer().gameRenderState().windowRenderState.appropriateLineWidth;
        if (!(base > 0.0f) || Float.isNaN(base)) {
            base = 2.5f;
        }
        return Math.max(1.0f, base * clamped * 0.5f);
    }

    /** "#rrggbb" to opaque ARGB, falling back to white for anything unparsable. */
    private static int colour(String hex) {
        if (hex != null) {
            String clean = hex.trim();
            if (clean.startsWith("#")) {
                clean = clean.substring(1);
            }
            if (clean.length() == 6) {
                try {
                    return 0xFF000000 | (Integer.parseInt(clean, 16) & 0xFFFFFF);
                } catch (NumberFormatException ignored) {
                    // fall through to white
                }
            }
        }
        return 0xFFFFFFFF;
    }
}
