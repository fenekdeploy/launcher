package to.fenek.skins.game;

import to.fenek.skins.rejoin.Rejoin;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.screens.ConnectScreen;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.gui.screens.multiplayer.JoinMultiplayerScreen;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.client.multiplayer.resolver.ServerAddress;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.contents.TranslatableContents;

/**
 * "The world is restarting…" in place of "Connection lost" for Minecraft 1.20.2 to
 * 1.21.1: it waits for the launcher's word ({@link Rejoin#state}) and joins the same address
 * again once the world is open.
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
            connect(new JoinMultiplayerScreen(new TitleScreen()), minecraft,
                    ServerAddress.parseString(word.address), server);
            return;
        }
        if (state == Rejoin.State.CLOSED) {
            closed = true;
            return;
        }
        silent = state == Rejoin.State.RESTARTING || state == Rejoin.State.OPEN ? 0 : silent + LOOK_EVERY;
        if (silent >= SILENT_TICKS || ticks >= MOST_TICKS) {
            givenUp = lost;
            minecraft.setScreen(lost);
        }
    }

    @Override
    public void render(GuiGraphics graphics, int mouseX, int mouseY, float partial) {
        super.render(graphics, mouseX, mouseY, partial);
        int x = width / 2;
        int y = height / 2 - 52;
        graphics.drawCenteredString(font, closed ? text.closedTitle : text.title, x, y, 0xFFFFFF);
        if (closed) {
            graphics.drawCenteredString(font, text.closed, x, y + 24, 0xAAAAAA);
            return;
        }
        graphics.drawCenteredString(font, text.why, x, y + 24, 0xAAAAAA);
        graphics.drawCenteredString(font, text.back, x, y + 36, 0xAAAAAA);
        int seconds = ticks / 20;
        graphics.drawCenteredString(font, String.format(text.waited, seconds / 60, seconds % 60), x, y + 60,
                0xFFFFFF);
    }

    /**
     * ConnectScreen.startConnecting, found by its argument types: 1.20.5 added a TransferState at
     * the end (passed as null), and Forge 1.20.2 to 1.20.4 runs with SRG names.
     */
    private static void connect(Screen back, Minecraft game, ServerAddress at, ServerData data) {
        for (java.lang.reflect.Method method : ConnectScreen.class.getDeclaredMethods()) {
            Class<?>[] types = method.getParameterTypes();
            if (!java.lang.reflect.Modifier.isStatic(method.getModifiers()) || types.length < 5
                    || types[0] != Screen.class || types[1] != Minecraft.class
                    || types[2] != ServerAddress.class || types[3] != ServerData.class
                    || types[4] != boolean.class) {
                continue;
            }
            Object[] args = new Object[types.length];
            args[0] = back;
            args[1] = game;
            args[2] = at;
            args[3] = data;
            args[4] = false;
            try {
                method.setAccessible(true);
                method.invoke(null, args);
                return;
            } catch (ReflectiveOperationException | RuntimeException e) {
                break;
            }
        }
        game.setScreen(back);
    }

    @Override
    public boolean shouldCloseOnEsc() {
        return false;
    }

    private void toMenu() {
        minecraft.setScreen(new JoinMultiplayerScreen(new TitleScreen()));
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

    /**
     * The reason in 1.21's DisconnectionDetails, a record whose one Component accessor it is;
     * found by type, as this layer also runs on 1.20.2 to 1.20.6, which lack the class, and its
     * names differ by loader.
     */
    private static Object detailsReason(Object details) throws ReflectiveOperationException {
        if (details == null || !details.getClass().isRecord()) {
            return null;
        }
        for (java.lang.reflect.RecordComponent part : details.getClass().getRecordComponents()) {
            if (part.getType() == Component.class) {
                java.lang.reflect.Method accessor = part.getAccessor();
                accessor.setAccessible(true);
                return accessor.invoke(details);
            }
        }
        return null;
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
                    } else if (field.getType().isRecord()) {
                        field.setAccessible(true);
                        value = detailsReason(field.get(screen));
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
