package dev.aetheris.client.gui;

import com.mojang.blaze3d.platform.InputConstants;
import dev.aetheris.client.config.ClientConfig;
import dev.aetheris.client.hud.HudRenderer;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.input.KeyEvent;
import net.minecraft.client.input.MouseButtonEvent;
import net.minecraft.network.chat.Component;

import java.util.ArrayList;
import java.util.List;

/**
 * In-game crosshair designer, opened from the PvP tab. Every edit goes into the menu's
 * draft config, so it is written to {@code config/aetheris-client.json} when the menu
 * closes (Done / Esc / Right Shift).
 *
 * <ul>
 *   <li>Prepared crosshairs: Classic, Cross, Dot, Circle, Diamond, X and T preset buttons.</li>
 *   <li>Pixel painter: click or drag with the left mouse button to paint cells, with the
 *       right mouse button to erase. The canvas can be 5x5 up to 15x15 cells (Grid stepper,
 *       existing art is kept centred) and the Size bar scales each cell from x0.25 (smaller
 *       than one GUI pixel per cell) up to x4, so the crosshair can be as small or as big
 *       as you like.</li>
 *   <li>Invert color toggle: the crosshair inverts whatever is behind it instead of using the
 *       selected colour (the live preview shows it over a light/dark checker).</li>
 *   <li>16 colour swatches, a live preview at whole-number zoom and Clear / Defaults.</li>
 * </ul>
 */
public final class CrosshairEditorScreen extends Screen {
    private static final String[] CROSSHAIR_COLORS = {
            "#ffffff", "#000000", "#ff5555", "#ffaa00",
            "#ffff55", "#55ff55", "#55ffff", "#7c8cff",
            "#ff55ff", "#c0c0c0", "#808080", "#aa0000",
            "#ff7f50", "#00ff7f", "#00bfff", "#b266ff"
    };
    private static final int PRESET_COLS = 4;
    private static final int PRESET_BTN_H = 15;
    private static final int PRESET_ROW_H = 18;
    private static final int SWATCH_SIZE = 10;
    private static final int SWATCH_STEP = SWATCH_SIZE + 3;
    private static final int PAINTER_HINT_H = 10;
    private static final int SLIDER_H = 8;

    private final AetherisMenuScreen parent;
    private final ClientConfig.PvpConfig pvp;
    private String status;
    private int statusColor = Ui.MUTED;
    /** True while left-dragging paint, false while right-dragging erase, null when idle. */
    private Boolean paintValue;
    private int lastPaintCol = -1;
    private int lastPaintRow = -1;
    /** True while the Size bar is being dragged. */
    private boolean sizeDrag;

    public CrosshairEditorScreen(AetherisMenuScreen parent) {
        super(Component.literal("Aetheris Crosshair"));
        this.parent = parent;
        this.pvp = parent.working.pvp;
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
    // Layout (all rectangles are in GUI pixels and shared by draw + input)
    // ------------------------------------------------------------------

    private int panelX0() { return 8; }
    private int panelY0() { return 8; }
    private int panelX1() { return Math.max(panelX0() + 200, width - 8); }
    private int panelY1() { return Math.max(panelY0() + 150, height - 8); }
    private int headerH() { return 26; }
    private int footerY() { return panelY1() - 6 - 16; }
    private int bodyY() { return panelY0() + headerH(); }
    private int bodyBottom() { return footerY() - 6; }
    private int bodyH() { return Math.max(40, bodyBottom() - bodyY()); }

    // Left column: preview on top, pixel painter below.
    private int colX() { return panelX0() + 8; }
    private int colW() { return Ui.clamp(Math.round((panelX1() - panelX0() - 24) * 0.38f), 92, 190); }
    private int previewY() { return bodyY() + 2; }
    private int previewH() { return Ui.clamp(Math.round(bodyH() * 0.38f), 44, 88); }
    private int painterLabelY() { return previewY() + previewH() + 6; }
    private int painterAreaY() { return painterLabelY() + 12; }
    private int painterAreaH() { return Math.max(20, bodyBottom() - PAINTER_HINT_H - painterAreaY()); }
    private int painterCell() {
        int grid = ClientConfig.normalizeGrid(pvp.crosshairGrid);
        return Ui.clamp(Math.min(colW(), painterAreaH()) / grid, 3, 18);
    }
    private int painterSide() { return ClientConfig.normalizeGrid(pvp.crosshairGrid) * painterCell(); }
    private int painterX() { return colX() + (colW() - painterSide()) / 2; }
    private int painterY() { return painterAreaY() + (painterAreaH() - painterSide()) / 2; }

    private int[] clearRect() {
        int w = 34;
        return new int[]{colX() + colW() - w, painterLabelY() - 1, w, 12};
    }

    // Right column: presets, Grid / Size steppers, colour palette.
    private int optsX() { return colX() + colW() + 10; }
    private int optsW() { return Math.max(60, panelX1() - 8 - optsX()); }
    private int stepperW() { return Math.max(48, Math.min(88, optsW() - 54)); }
    private int stepperX() { return optsX() + optsW() - stepperW(); }
    private int stepperH() { return Math.min(14, Math.max(11, rowH() - 1)); }

    private int presetRows() {
        return (ClientConfig.CROSSHAIR_PRESET_NAMES.length + PRESET_COLS - 1) / PRESET_COLS;
    }
    private int[] presetRect(int index) {
        int gap = 3;
        int bw = Math.max(20, (optsW() - gap * (PRESET_COLS - 1)) / PRESET_COLS);
        int col = index % PRESET_COLS;
        int row = index / PRESET_COLS;
        return new int[]{optsX() + col * (bw + gap), bodyY() + 11 + row * PRESET_ROW_H, bw, PRESET_BTN_H};
    }
    private int gridRowY() { return bodyY() + 11 + presetRows() * PRESET_ROW_H + 2; }
    private int paletteCols() { return optsW() >= 8 * SWATCH_STEP - 3 ? 8 : 4; }
    private int paletteRows() { return (CROSSHAIR_COLORS.length + paletteCols() - 1) / paletteCols(); }
    private int paletteH() { return paletteRows() * SWATCH_STEP; }
    private int rowH() {
        int avail = bodyH() - (gridRowY() - bodyY()) - 11 - paletteH();
        return Ui.clamp(avail / 3, 12, 18);
    }
    private int sizeRowY() { return gridRowY() + rowH(); }
    /** Row with the "Invert color" toggle, below Size and above the colour palette. */
    private int invertRowY() { return sizeRowY() + rowH(); }
    private int sliderY() { return sizeRowY() + (rowH() - SLIDER_H) / 2; }
    private int colorLabelY() { return invertRowY() + rowH() + 3; }
    private int paletteY() { return colorLabelY() + 11; }

    private boolean invertHit(double mx, double my) {
        return Ui.inRect(mx, my, optsX(), invertRowY(), optsW(), rowH());
    }

    private int[] swatchRect(int index) {
        int col = index % paletteCols();
        int row = index / paletteCols();
        return new int[]{optsX() + col * SWATCH_STEP, paletteY() + row * SWATCH_STEP, SWATCH_SIZE, SWATCH_SIZE};
    }

    private boolean enabledHit(double mx, double my) {
        int labelW = font.width("Custom crosshair");
        return Ui.inRect(mx, my, panelX1() - 17 - labelW, panelY0() + 8, labelW + 24, 16);
    }

    private int[] doneRect() {
        int w = 46;
        return new int[]{panelX1() - 8 - w, footerY(), w, 16};
    }

    private int[] defaultsRect() {
        int w = 52;
        int[] done = doneRect();
        return new int[]{done[0] - 4 - w, footerY(), w, 16};
    }

    // ------------------------------------------------------------------
    // Pattern helpers
    // ------------------------------------------------------------------

    private int grid() { return ClientConfig.normalizeGrid(pvp.crosshairGrid); }

    private List<String> pattern() {
        return ClientConfig.normalizePattern(pvp.crosshairPattern, grid());
    }

    private boolean matchesPreset(int index) {
        if (grid() != 11) {
            return false;
        }
        return pattern().equals(ClientConfig.crosshairPreset(index));
    }

    /** Cell under the mouse in the painter, or null when outside the canvas. */
    private int[] painterCellAt(double mx, double my) {
        int cell = painterCell();
        int g = grid();
        int px = painterX();
        int py = painterY();
        if (mx < px || my < py || mx >= px + g * cell || my >= py + g * cell) {
            return null;
        }
        return new int[]{(int) ((mx - px) / cell), (int) ((my - py) / cell)};
    }

    private void setPixel(int col, int row, boolean filled) {
        int g = grid();
        if (col < 0 || row < 0 || col >= g || row >= g) {
            return;
        }
        List<String> rows = new ArrayList<>(pattern());
        String oldRow = rows.get(row);
        char wanted = filled ? '#' : '.';
        if (oldRow.charAt(col) == wanted) {
            return;
        }
        rows.set(row, oldRow.substring(0, col) + wanted + oldRow.substring(col + 1));
        pvp.crosshairPattern = rows;
    }

    private void clearPainter() {
        int g = grid();
        List<String> rows = new ArrayList<>(g);
        for (int i = 0; i < g; i++) {
            rows.add(".".repeat(g));
        }
        pvp.crosshairPattern = rows;
    }

    private void changeGrid(int direction) {
        int oldGrid = grid();
        int[] options = ClientConfig.CROSSHAIR_GRIDS;
        int idx = 0;
        for (int i = 0; i < options.length; i++) {
            if (options[i] == oldGrid) {
                idx = i;
            }
        }
        int newGrid = options[Ui.clamp(idx + direction, 0, options.length - 1)];
        if (newGrid == oldGrid) {
            return;
        }
        // Keep the existing art centred: crop when shrinking, pad with empty cells when growing.
        List<String> old = pattern();
        List<String> resized = new ArrayList<>(newGrid);
        for (int r = 0; r < newGrid; r++) {
            resized.add(".".repeat(newGrid));
        }
        int offset = (newGrid - oldGrid) / 2;
        for (int r = 0; r < oldGrid; r++) {
            int nr = r + offset;
            if (nr < 0 || nr >= newGrid) {
                continue;
            }
            String oldRow = old.get(r);
            for (int c = 0; c < oldGrid; c++) {
                if (oldRow.charAt(c) != '#') {
                    continue;
                }
                int nc = c + offset;
                if (nc < 0 || nc >= newGrid) {
                    continue;
                }
                String row = resized.get(nr);
                resized.set(nr, row.substring(0, nc) + "#" + row.substring(nc + 1));
            }
        }
        pvp.crosshairGrid = newGrid;
        pvp.crosshairPattern = resized;
    }

    private void applyPreset(int index) {
        pvp.crosshairGrid = 11;
        pvp.crosshairPattern = new ArrayList<>(ClientConfig.crosshairPreset(index));
        status = "Preset: " + ClientConfig.CROSSHAIR_PRESET_NAMES[index];
        statusColor = Ui.GREEN;
    }

    private void applySizeAt(double mx) {
        float progress = Ui.sliderProgress(mx, stepperX(), stepperW());
        pvp.crosshairPixelSize = ClientConfig.pixelSizeFromProgress(progress);
    }

    private void resetToDefaults() {
        pvp.crosshairGrid = 11;
        pvp.crosshairPixelSize = 2.0f;
        pvp.crosshairColor = "#ffffff";
        pvp.crosshairInvert = false;
        pvp.crosshairPattern = ClientConfig.defaultCrosshairPattern();
    }

    // ------------------------------------------------------------------
    // Input
    // ------------------------------------------------------------------

    @Override
    public boolean mouseClicked(MouseButtonEvent event, boolean doubleClick) {
        double mx = event.x();
        double my = event.y();

        if (event.isRightMouse()) {
            // Right-click (and drag) erases painted cells.
            int[] cell = painterCellAt(mx, my);
            if (cell != null) {
                paintValue = Boolean.FALSE;
                lastPaintCol = cell[0];
                lastPaintRow = cell[1];
                setPixel(cell[0], cell[1], false);
            }
            return true;
        }
        if (!event.isLeftMouse()) {
            return true;
        }
        status = null;

        int[] done = doneRect();
        if (Ui.inRect(mx, my, done[0], done[1], done[2], done[3])) {
            onClose();
            return true;
        }
        int[] defaults = defaultsRect();
        if (Ui.inRect(mx, my, defaults[0], defaults[1], defaults[2], defaults[3])) {
            resetToDefaults();
            status = "Reset to the default crosshair";
            statusColor = Ui.MUTED;
            return true;
        }
        if (enabledHit(mx, my)) {
            pvp.customCrosshair = !pvp.customCrosshair;
            return true;
        }
        // Pixel painter: left-click (and drag) paints cells.
        int[] cell = painterCellAt(mx, my);
        if (cell != null) {
            paintValue = Boolean.TRUE;
            lastPaintCol = cell[0];
            lastPaintRow = cell[1];
            setPixel(cell[0], cell[1], true);
            return true;
        }
        int[] clear = clearRect();
        if (Ui.inRect(mx, my, clear[0], clear[1], clear[2], clear[3])) {
            clearPainter();
            status = "Canvas cleared - pick a preset or paint again";
            statusColor = Ui.MUTED;
            return true;
        }
        // Presets
        for (int i = 0; i < ClientConfig.CROSSHAIR_PRESET_NAMES.length; i++) {
            int[] r = presetRect(i);
            if (Ui.inRect(mx, my, r[0], r[1], r[2], r[3])) {
                applyPreset(i);
                return true;
            }
        }
        // Grid (canvas size) and Size (pixels per cell) steppers
        int sx = stepperX();
        int sw = stepperW();
        int sh = stepperH();
        if (Ui.stepperMinusHit(mx, my, sx, gridRowY(), sw, sh)) {
            changeGrid(-1);
            return true;
        }
        if (Ui.stepperPlusHit(mx, my, sx, gridRowY(), sw, sh)) {
            changeGrid(1);
            return true;
        }
        // Size bar: click or drag along the track to scale the crosshair.
        if (Ui.sliderHit(mx, my, sx, sliderY(), sw, SLIDER_H)) {
            sizeDrag = true;
            applySizeAt(mx);
            return true;
        }
        // Invert color toggle
        if (invertHit(mx, my)) {
            pvp.crosshairInvert = !pvp.crosshairInvert;
            status = pvp.crosshairInvert ? "Invert color on - the crosshair inverts what is behind it"
                    : "Invert color off - using the selected color";
            statusColor = Ui.MUTED;
            return true;
        }
        // Colour palette
        for (int i = 0; i < CROSSHAIR_COLORS.length; i++) {
            int[] r = swatchRect(i);
            if (Ui.inRect(mx, my, r[0], r[1], r[2], r[3])) {
                pvp.crosshairColor = CROSSHAIR_COLORS[i];
                return true;
            }
        }
        return true;
    }

    @Override
    public boolean mouseDragged(MouseButtonEvent event, double dragX, double dragY) {
        if (sizeDrag) {
            applySizeAt(event.x());
            return true;
        }
        if (paintValue == null) {
            return false;
        }
        int[] cell = painterCellAt(event.x(), event.y());
        if (cell != null && (cell[0] != lastPaintCol || cell[1] != lastPaintRow)) {
            lastPaintCol = cell[0];
            lastPaintRow = cell[1];
            setPixel(cell[0], cell[1], paintValue);
        }
        return true;
    }

    @Override
    public boolean mouseReleased(MouseButtonEvent event) {
        boolean wasDragging = sizeDrag || paintValue != null;
        sizeDrag = false;
        paintValue = null;
        lastPaintCol = -1;
        lastPaintRow = -1;
        return wasDragging || super.mouseReleased(event);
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
        int mx = ex.mouseX();
        int my = ex.mouseY();
        // Screen.extractRenderStateWithTooltipAndSubtitles draws the background first (blur
        // skipped, see extractBlurredBackground); lay our dark veil on top.
        Ui.fill(ex, 0, 0, width, height, 0xA610141C);

        int px0 = panelX0();
        int py0 = panelY0();
        int px1 = panelX1();
        int py1 = panelY1();
        Ui.fill(ex, px0 + 1, py0 + 2, px1 + 1, py1 + 2, 0x66000000);
        Ui.fill(ex, px0, py0, px1, py1, Ui.PANEL_BG);
        Ui.fill(ex, px0 + 1, py0 + 1, px1 - 1, py0 + 3, Ui.ACCENT);
        Ui.outline(ex, px0, py0, px1 - px0, py1 - py0, Ui.BORDER);

        renderHeader(ex, mx, my);
        renderPreview(ex);
        renderPainter(ex, mx, my);
        renderOptions(ex, mx, my);
        renderFooter(ex, mx, my);
    }

    private void renderHeader(GuiGraphicsExtractor ex, int mx, int my) {
        int hy = panelY0() + 8;
        Ui.textShadow(ex, font, "CROSSHAIR", panelX0() + 10, hy, Ui.ACCENT_HOVER);
        String label = "Custom crosshair";
        int labelW = font.width(label);
        int labelX = panelX1() - 17 - labelW;
        int subX = panelX0() + 10 + font.width("CROSSHAIR") + 8;
        int subMax = labelX - subX - 8;
        if (subMax > 24) {
            Ui.text(ex, font, Ui.fit(font, "Pick a preset or paint your own", subMax), subX, hy + 1, Ui.MUTED);
        }
        boolean hover = enabledHit(mx, my);
        if (hover) {
            Ui.outline(ex, labelX - 3, hy - 2, labelW + 14, 15, Ui.ACCENT_DIM);
        }
        Ui.drawCheckbox(ex, panelX1() - 10 - 9, hy + 1, pvp.customCrosshair, false);
        Ui.text(ex, font, label, labelX, hy + 1, pvp.customCrosshair ? Ui.TEXT : Ui.AMBER);
        Ui.fill(ex, panelX0() + 1, panelY0() + headerH() - 1, panelX1() - 1, panelY0() + headerH(), Ui.BORDER_SOFT);
    }

    private void renderPreview(GuiGraphicsExtractor ex) {
        int px = colX();
        int py = previewY();
        int pw = colW();
        int ph = previewH();
        Ui.frame(ex, px, py, pw, ph, Ui.FIELD_BG, Ui.BORDER_SOFT);
        int cx = px + pw / 2;
        int cy = py + ph / 2;
        if (pvp.crosshairInvert) {
            // Light/dark checker so the inversion blend is visible in the preview.
            int cs = 8;
            for (int yy = py + 1, row = 0; yy < py + ph - 1; yy += cs, row++) {
                for (int xx = px + 1, col = 0; xx < px + pw - 1; xx += cs, col++) {
                    int x2 = Math.min(xx + cs, px + pw - 1);
                    int y2 = Math.min(yy + cs, py + ph - 1);
                    Ui.fill(ex, xx, yy, x2, y2, ((row + col) & 1) == 0 ? 0xFF141924 : 0xFFC9D2E6);
                }
            }
        }
        // Faint centre guidelines behind the crosshair.
        Ui.fill(ex, px + 1, cy, px + pw - 1, cy + 1, 0x14FFFFFF);
        Ui.fill(ex, cx, py + 1, cx + 1, py + ph - 1, 0x14FFFFFF);
        Ui.text(ex, font, "PREVIEW", px + 5, py + 5, Ui.MUTED);

        int g = grid();
        float realSize = g * ClientConfig.clampPixelSize(pvp.crosshairPixelSize);
        int zoom = Ui.clamp((int) ((Math.min(pw, ph) - 14) / Math.max(1.0f, realSize)), 1, 8);
        HudRenderer.drawCrosshair(ex, cx, cy, pvp, zoom);
        if (zoom > 1) {
            String zoomText = "x" + zoom;
            Ui.text(ex, font, zoomText, px + pw - 5 - font.width(zoomText), py + ph - 11, Ui.MUTED);
        }
    }

    private void renderPainter(GuiGraphicsExtractor ex, int mx, int my) {
        int labelY = painterLabelY();
        Ui.text(ex, font, "PAINT", colX(), labelY, Ui.TEXT_DIM);
        int[] clear = clearRect();
        Ui.drawButton(ex, font, "Clear", clear[0], clear[1], clear[2], clear[3], mx, my, false, false);

        int g = grid();
        int cell = painterCell();
        int side = g * cell;
        int ox = painterX();
        int oy = painterY();
        Ui.frame(ex, ox - 1, oy - 1, side + 2, side + 2, Ui.FIELD_BG, Ui.BORDER_SOFT);

        List<String> rows = pattern();
        // Subtle cell grid so every paintable pixel is visible.
        for (int i = 0; i <= g; i++) {
            Ui.fill(ex, ox + i * cell, oy, ox + i * cell + 1, oy + side, 0x10FFFFFF);
            Ui.fill(ex, ox, oy + i * cell, ox + side, oy + i * cell + 1, 0x10FFFFFF);
        }
        int color = parseHex(pvp.crosshairColor);
        for (int r = 0; r < g; r++) {
            String row = rows.get(r);
            for (int c = 0; c < g; c++) {
                if (row.charAt(c) == '#') {
                    Ui.fill(ex, ox + c * cell, oy + r * cell, ox + (c + 1) * cell, oy + (r + 1) * cell, color);
                }
            }
        }
        // Highlight the centre cell's column/row faintly and the hovered cell.
        int[] hover = painterCellAt(mx, my);
        if (hover != null) {
            int hx = ox + hover[0] * cell;
            int hy = oy + hover[1] * cell;
            Ui.outline(ex, hx, hy, cell, cell, paintValue != null && !paintValue ? Ui.RED : Ui.ACCENT_HOVER);
        }
        int hintY = bodyBottom() - 9;
        Ui.text(ex, font, Ui.fit(font, "Left: paint  ·  Right: erase", colW()), colX(), hintY, Ui.MUTED);
    }

    private void renderOptions(GuiGraphicsExtractor ex, int mx, int my) {
        int x = optsX();
        int sw = stepperW();
        int sx = stepperX();
        int sh = stepperH();

        // Presets
        Ui.text(ex, font, "Presets", x, bodyY(), Ui.TEXT_DIM);
        for (int i = 0; i < ClientConfig.CROSSHAIR_PRESET_NAMES.length; i++) {
            int[] r = presetRect(i);
            boolean active = matchesPreset(i);
            Ui.drawButton(ex, font, ClientConfig.CROSSHAIR_PRESET_NAMES[i], r[0], r[1], r[2], r[3], mx, my, active, false);
        }

        // Grid (canvas size) stepper and Size bar (relative crosshair scale, no pixel units)
        Ui.text(ex, font, "Grid", x, gridRowY() + 2, Ui.TEXT_DIM);
        Ui.drawStepper(ex, font, sx, gridRowY(), sw, sh, grid() + " x " + grid(), mx, my, true);
        Ui.text(ex, font, "Size", x, sizeRowY() + 2, Ui.TEXT_DIM);
        String sizeText = ClientConfig.formatPixelSize(pvp.crosshairPixelSize);
        Ui.text(ex, font, sizeText, sx - 6 - font.width(sizeText), sizeRowY() + 2, Ui.TEXT);
        Ui.drawSlider(ex, sx, sliderY(), sw, SLIDER_H,
                ClientConfig.pixelSizeProgress(pvp.crosshairPixelSize), mx, my, true);

        // Invert color: whole row is the hit target so it is easy to toggle.
        int invertY = invertRowY();
        boolean invertHover = invertHit(mx, my);
        if (invertHover) {
            Ui.roundedFrame(ex, x - 2, invertY, optsW() + 4, rowH(), 3, Ui.ROW_HOVER, 0, 0);
        }
        Ui.text(ex, font, "Invert color", x, invertY + Math.max(0, (rowH() - 9) / 2), pvp.crosshairInvert ? Ui.TEXT : Ui.TEXT_DIM);
        Ui.drawCheckbox(ex, sx + sw - 9, invertY + (rowH() - 8) / 2, pvp.crosshairInvert, false);

        // Colour palette
        Ui.text(ex, font, "Color", x, colorLabelY(), Ui.TEXT_DIM);
        String selected = Ui.normalizeHex(pvp.crosshairColor);
        for (int i = 0; i < CROSSHAIR_COLORS.length; i++) {
            int[] r = swatchRect(i);
            String hex = CROSSHAIR_COLORS[i];
            Ui.fill(ex, r[0], r[1], r[0] + r[2], r[1] + r[3], 0xFF000000 | (parseHex(hex) & 0xFFFFFF));
            boolean isSelected = Ui.normalizeHex(hex).equals(selected);
            boolean hover = Ui.inRect(mx, my, r[0], r[1], r[2], r[3]);
            if (isSelected) {
                Ui.outline(ex, r[0] - 1, r[1] - 1, r[2] + 2, r[3] + 2, Ui.TEXT);
            } else if (hover) {
                Ui.outline(ex, r[0], r[1], r[2], r[3], Ui.TEXT);
            } else {
                Ui.outline(ex, r[0], r[1], r[2], r[3], 0x66000000);
            }
        }
    }

    private void renderFooter(GuiGraphicsExtractor ex, int mx, int my) {
        int fy = footerY();
        Ui.fill(ex, panelX0() + 8, fy - 5, panelX1() - 8, fy - 4, Ui.BORDER_SOFT);

        int[] defaults = defaultsRect();
        int leftMax = defaults[0] - 6 - (panelX0() + 10);
        if (leftMax > 20) {
            String left = status != null ? status : "Changes save with Done in the menu.";
            Ui.text(ex, font, Ui.fit(font, left, leftMax), panelX0() + 10, fy + 4, status != null ? statusColor : Ui.MUTED);
        }
        Ui.drawButton(ex, font, "Defaults", defaults[0], defaults[1], defaults[2], defaults[3], mx, my, false, false);
        int[] done = doneRect();
        Ui.drawButton(ex, font, "Done", done[0], done[1], done[2], done[3], mx, my, true, false);
    }

    private static int parseHex(String hex) {
        try {
            String clean = (hex == null ? "#ffffff" : hex.trim()).toLowerCase(java.util.Locale.ROOT);
            if (clean.startsWith("#")) {
                clean = clean.substring(1);
            }
            return 0xFF000000 | (Integer.parseInt(clean, 16) & 0xFFFFFF);
        } catch (RuntimeException ignored) {
            return 0xFFFFFFFF;
        }
    }
}
