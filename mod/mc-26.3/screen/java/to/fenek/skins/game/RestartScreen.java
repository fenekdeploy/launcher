package to.fenek.skins.game;

import to.fenek.skins.rejoin.Rejoin;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.screens.ConnectScreen;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.gui.screens.multiplayer.JoinMultiplayerScreen;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.client.multiplayer.resolver.ServerAddress;
import net.minecraft.network.DisconnectionDetails;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.contents.TranslatableContents;

/**
 * "The world is restarting…" in place of "Connection lost" for Minecraft 26.3: it
 * waits for the launcher's word ({@link Rejoin#state}) and joins the same address again once
 * the world is open.
 */
public final class RestartScreen extends Screen {
    /** With no word of a restart this long, the game's own screen comes back. */
    static final int SILENT_TICKS = 20 * 30;
    /** A world said open all along may have restarted between two looks: one try then. */
    static final int OPEN_TRY_TICKS = 20 * 30;
    /** The longest wait: the launcher holds the room 5 minutes at most. */
    static final int MOST_TICKS = 20 * 60 * 6;
    private static final int LOOK_EVERY = 20;

    /** The game's own screen this one gave way to: never replaced again. */
    private static Screen givenUp;

    private final Screen lost;
    private final ServerData server;
    private final Rejoin.Text text;
    private int ticks;
    private int silent;
    private boolean sawRestart;
    private boolean closed;

    RestartScreen(Screen lost, ServerData server, String lang) {
        this(lost, server, Rejoin.Text.of(lang));
    }

    private RestartScreen(Screen lost, ServerData server, Rejoin.Text text) {
        super(Component.literal(text.title));
        this.lost = lost;
        this.server = server;
        this.text = text;
    }

    @Override
    protected void init() {
        addRenderableWidget(Button.builder(Component.literal(text.menu), b -> toMenu())
                .bounds(width / 2 - 100, height / 2 + 48, 200, 20).build());
    }

    @Override
    public void tick() {
        ticks++;
        if (closed || ticks % LOOK_EVERY != 0) {
            return;
        }
        Rejoin.Word word = Rejoin.word();
        Rejoin.State state = word.state;
        if (state == Rejoin.State.RESTARTING) {
            sawRestart = true;
        }
        boolean join = sawRestart || ticks >= OPEN_TRY_TICKS;
        if (state == Rejoin.State.OPEN && join && server != null && word.address != null) {
            Joined.rejoining = true;
            ConnectScreen.startConnecting(new JoinMultiplayerScreen(new TitleScreen()), minecraft,
                    ServerAddress.parseString(word.address), server, false, null);
            return;
        }
        if (state == Rejoin.State.CLOSED) {
            closed = true;
            return;
        }
        silent = state == Rejoin.State.RESTARTING || state == Rejoin.State.OPEN ? 0 : silent + LOOK_EVERY;
        if (silent >= SILENT_TICKS || ticks >= MOST_TICKS) {
            givenUp = lost;
            Across.setScreen(minecraft, lost);
        }
    }

    @Override
    public void extractRenderState(GuiGraphicsExtractor graphics, int mouseX, int mouseY, float partial) {
        super.extractRenderState(graphics, mouseX, mouseY, partial);
        int x = width / 2;
        int y = height / 2 - 52;
        graphics.centeredText(font, closed ? text.closedTitle : text.title, x, y, 0xFFFFFFFF);
        if (closed) {
            graphics.centeredText(font, text.closed, x, y + 24, 0xFFAAAAAA);
            return;
        }
        graphics.centeredText(font, text.why, x, y + 24, 0xFFAAAAAA);
        graphics.centeredText(font, text.back, x, y + 36, 0xFFAAAAAA);
        int seconds = ticks / 20;
        graphics.centeredText(font, String.format(text.waited, seconds / 60, seconds % 60), x, y + 60,
                0xFFFFFFFF);
    }

    @Override
    public boolean shouldCloseOnEsc() {
        return false;
    }

    private void toMenu() {
        Across.setScreen(minecraft, new JoinMultiplayerScreen(new TitleScreen()));
    }

    /** The screen to show for {@code next}: this one when a room connection was lost. */
    public static Screen instead(Minecraft game, Screen next) {
        try {
            if (next == null && game.level != null) {
                Joined.inWorld(game);
            }
            if (game.level == null && (next instanceof TitleScreen || next instanceof JoinMultiplayerScreen)) {
                // Left for the menu: a server that is then not reached is not the room lost.
                Joined.left();
                givenUp = null;
            }
            if (next != null && next == givenUp) {
                return next;
            }
            if (!(next instanceof net.minecraft.client.gui.screens.DisconnectedScreen) || Joined.server == null
                    || !Rejoin.lostConnection(reasonKey(next)) || !Rejoin.ours(Joined.address)) {
                return next;
            }
            return new RestartScreen(next, Joined.server, game.options.languageCode);
        } catch (RuntimeException | LinkageError e) {
            return next;
        }
    }

    /** A field of 1.20.5's DisconnectionDetails; none before, where the class is missing. */
    private static boolean details(Class<?> type) {
        try {
            return DisconnectionDetails.class.isAssignableFrom(type);
        } catch (LinkageError e) {
            return false;
        }
    }

    /** The translation key of the reason a disconnected screen gives, found by type. */
    static String reasonKey(Screen screen) {
        for (Class<?> type = screen.getClass(); type != null && type != Screen.class; type = type.getSuperclass()) {
            for (java.lang.reflect.Field field : type.getDeclaredFields()) {
                try {
                    Object value;
                    if (Component.class.isAssignableFrom(field.getType())) {
                        field.setAccessible(true);
                        value = field.get(screen);
                    } else if (details(field.getType())) {
                        field.setAccessible(true);
                        Object details = field.get(screen);
                        value = details == null ? null : ((DisconnectionDetails) details).reason();
                    } else {
                        continue;
                    }
                    if (value instanceof Component component
                            && component.getContents() instanceof TranslatableContents translatable
                            && Rejoin.lostConnection(translatable.getKey())) {
                        return translatable.getKey();
                    }
                } catch (ReflectiveOperationException | RuntimeException e) {
                    // Not this field.
                }
            }
        }
        return null;
    }

    /** The server the game is in, kept each time it enters a world. */
    public static final class Joined {
        static volatile ServerData server;
        static volatile String address;
        /** The next join is this screen's. */
        static volatile boolean rejoining;

        private Joined() {}

        /** The player is back in the menu. */
        static void left() {
            server = null;
            address = null;
            rejoining = false;
        }

        /** The game is in a world: its server kept, and counted once when it came back by itself. */
        static void inWorld(Minecraft game) {
            ServerData data = game.getCurrentServer();
            server = data;
            if (data == null) {
                address = null;
            } else {
                ServerAddress at = ServerAddress.parseString(data.ip);
                address = at.getHost() + ":" + at.getPort();
            }
            if (rejoining) {
                rejoining = false;
                Rejoin.rejoined();
            }
        }
    }
}
