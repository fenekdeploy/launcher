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
 * "The world is restarting…" and "Connection to the world lost" in place of
 * "Connection lost" for Minecraft 26.3: it waits for the launcher's
 * word ({@link Rejoin.Wait}) and joins the same address again once the world is open.
 */
public final class RestartScreen extends Screen {
    /** The game's own screen this one gave way to: never replaced again. */
    private static Screen givenUp;

    private final Screen lost;
    private final ServerData server;
    private final Rejoin.Text text;
    private final Rejoin.Wait wait;

    RestartScreen(Screen lost, ServerData server, String lang) {
        this(lost, server, Rejoin.Text.of(lang));
    }

    private RestartScreen(Screen lost, ServerData server, Rejoin.Text text) {
        super(Component.literal(text.lostTitle));
        this.lost = lost;
        this.server = server;
        this.text = text;
        this.wait = Rejoin.Wait.of(text);
    }

    @Override
    protected void init() {
        addRenderableWidget(Button.builder(Component.literal(text.menu), b -> toMenu())
                .bounds(width / 2 - 100, height / 2 + 48, 200, 20).build());
    }

    @Override
    public void tick() {
        if (!wait.looks()) {
            return;
        }
        Rejoin.Word word = Rejoin.word();
        Rejoin.Wait.Next next = wait.next(word);
        if (next == Rejoin.Wait.Next.JOIN && server != null) {
            Joined.rejoining = true;
            ConnectScreen.startConnecting(new JoinMultiplayerScreen(new TitleScreen()), minecraft,
                    ServerAddress.parseString(word.address), server, false, null);
            return;
        }
        if (next == Rejoin.Wait.Next.GIVE_UP) {
            givenUp = lost;
            Across.setScreen(minecraft, lost);
        }
    }

    @Override
    public void extractRenderState(GuiGraphicsExtractor graphics, int mouseX, int mouseY, float partial) {
        super.extractRenderState(graphics, mouseX, mouseY, partial);
        int x = width / 2;
        int y = height / 2 - 52;
        graphics.centeredText(font, wait.title(), x, y, 0xFFFFFFFF);
        graphics.centeredText(font, wait.why(), x, y + 24, 0xFFAAAAAA);
        graphics.centeredText(font, wait.back(), x, y + 36, 0xFFAAAAAA);
        graphics.centeredText(font, wait.waited(), x, y + 60, 0xFFFFFFFF);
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
            Rejoin.Wait.over();
        }

        /** The game is in a world: its server kept, and counted once when it came back by itself. */
        static void inWorld(Minecraft game) {
            ServerData data = game.getCurrentServer();
            server = data;
            Rejoin.Wait.over();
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
