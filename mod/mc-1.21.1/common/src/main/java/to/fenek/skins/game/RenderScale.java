package to.fenek.skins.game;

import com.mojang.blaze3d.pipeline.RenderTarget;
import com.mojang.blaze3d.pipeline.TextureTarget;
import net.minecraft.client.Minecraft;
import java.util.function.Consumer;
import org.lwjgl.opengl.GL11;

/**
 * Render scale: with {@code -Dfenekskins.scale=<percent>} (50 to 99) the world draws
 * into a picture that much smaller, which is then stretched over the game's own picture
 * before the interface draws at full size. Fewer pixels for the graphics card to fill; text,
 * menus and the cursor stay sharp. Off with Fabulous graphics, whose own pictures follow the
 * window, and with Iris, which draws the world its own way.
 */
public final class RenderScale {
    static final int PERCENT = percent(System.getProperty("fenekskins.scale"));
    private static final boolean IRIS = present("net.irisshaders.iris.Iris") || present("net.coderbot.iris.Iris");
    private static TextureTarget scaled;
    private static RenderTarget full;

    private RenderScale() {}

    static int percent(String value) {
        try {
            int percent = Integer.parseInt(value == null ? "" : value.trim());
            return percent >= 50 && percent <= 99 ? percent : 100;
        } catch (NumberFormatException e) {
            return 100;
        }
    }

    private static boolean present(String name) {
        try {
            Class.forName(name, false, RenderScale.class.getClassLoader());
            return true;
        } catch (Throwable e) {
            return false;
        }
    }

    /**
     * Before the world draws: the main picture becomes the smaller one, put in the game's
     * place by {@code put} (the loaders' accessor; the agents build this class without it).
     */
    public static void begin(Consumer<RenderTarget> put) {
        if (PERCENT >= 100 || IRIS || full != null) {
            return;
        }
        Minecraft game = Minecraft.getInstance();
        if (game.useShaderTransparency()) {
            return;
        }
        RenderTarget main = game.getMainRenderTarget();
        int width = Math.max(1, main.width * PERCENT / 100);
        int height = Math.max(1, main.height * PERCENT / 100);
        if (scaled == null) {
            scaled = new TextureTarget(width, height, true, Minecraft.ON_OSX);
            scaled.setFilterMode(GL11.GL_LINEAR);
        } else if (scaled.width != width || scaled.height != height) {
            scaled.resize(width, height, Minecraft.ON_OSX);
            scaled.setFilterMode(GL11.GL_LINEAR);
        }
        full = main;
        put.accept(scaled);
        scaled.clear(Minecraft.ON_OSX);
        scaled.bindWrite(true);
    }

    /** After the world drew: stretched over the game's own picture, which is main again. */
    public static void end(Consumer<RenderTarget> put) {
        if (full == null) {
            return;
        }
        RenderTarget main = full;
        full = null;
        put.accept(main);
        main.bindWrite(true);
        scaled.blitToScreen(main.width, main.height, true);
        main.bindWrite(true);
    }
}
