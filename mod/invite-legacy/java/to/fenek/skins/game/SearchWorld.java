package to.fenek.skins.game;

import java.util.function.Consumer;
import java.util.function.Supplier;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiScreen;
import net.minecraft.server.integrated.IntegratedServer;
import net.minecraft.world.WorldSettings;
import to.fenek.skins.probe.Probe;

/**
 * "Find the culprit in this world" for 1.7.10 to 1.13.2: the world's ticks, and
 * opening the world, which these games cannot do from their command line.
 *
 * <p>The world opens from a screen's tick, as from the game's own list of worlds. A task
 * given to the client would run while the client holds the lock of its queue, and a mod's
 * task from the starting server would wait for that lock for ever.
 */
final class SearchWorld implements Probe.Ticks, Probe.Opener {
    private final Supplier<Minecraft> client;
    private final Consumer<Runnable> later;

    /** {@code later} runs a task on the client's thread. */
    SearchWorld(Supplier<Minecraft> client, Consumer<Runnable> later) {
        this.client = client;
        this.later = later;
    }

    @Override
    public long now() {
        Minecraft game = client.get();
        IntegratedServer server = game == null ? null : game.getIntegratedServer();
        return server == null ? -1 : server.getTickCounter();
    }

    @Override
    public void open(String folder) {
        later.accept(() -> client.get().displayGuiScreen(new Opening(folder)));
    }

    /** An empty screen that opens the world at its first tick. */
    private final class Opening extends GuiScreen {
        private String folder;

        Opening(String folder) {
            this.folder = folder;
        }

        /** The screen's tick up to 1.12.2. */
        public void updateScreen() {
            openOnce();
        }

        /** The screen's tick in 1.13.2. */
        public void tick() {
            openOnce();
        }

        private void openOnce() {
            String world = folder;
            folder = null;
            if (world != null) {
                client.get().launchIntegratedServer(world, world, (WorldSettings) null);
            }
        }
    }
}
