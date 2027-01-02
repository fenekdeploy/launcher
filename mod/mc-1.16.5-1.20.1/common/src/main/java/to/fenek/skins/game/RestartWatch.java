package to.fenek.skins.game;

import to.fenek.skins.rejoin.RejoinWatch;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.ConnectScreen;
import net.minecraft.client.gui.screens.DisconnectedScreen;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.gui.screens.multiplayer.JoinMultiplayerScreen;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.network.Connection;
import net.minecraft.network.chat.Component;

/**
 * What {@link RejoinWatch} asks of the game from 1.14 to 1.20.1. How a "Connection lost" screen
 * is made and how a server is joined changed on the way, so both are found by what they take.
 */
final class RestartWatch implements RejoinWatch.Game {
    /** The server as the game knew it when the player came in; null when joined at the start before 1.20. */
    private ServerData server;

    @Override
    public void later(Runnable task) {
        Minecraft game = Minecraft.getInstance();
        if (game != null) {
            game.execute(task);
        }
    }

    @Override
    public Object screen() {
        return Minecraft.getInstance().screen;
    }

    @Override
    public RejoinWatch.Kind kind(Object screen) {
        if (screen instanceof DisconnectedScreen) {
            return RejoinWatch.Kind.LOST;
        }
        return screen instanceof TitleScreen || screen instanceof JoinMultiplayerScreen
            ? RejoinWatch.Kind.MENU : RejoinWatch.Kind.OTHER;
    }

    @Override
    public boolean inWorld() {
        return Minecraft.getInstance().level != null;
    }

    @Override
    public String address() {
        Minecraft game = Minecraft.getInstance();
        Connection connection;
        try {
            // Releases name the listener's own method for it in two ways.
            connection = RejoinWatch.given(game.getConnection(), Connection.class);
        } catch (ReflectiveOperationException e) {
            return null;
        }
        SocketAddress at = connection == null ? null : connection.getRemoteAddress();
        server = game.getCurrentServer();
        if (!(at instanceof InetSocketAddress)) {
            // The game's own server.
            return at == null ? null : "";
        }
        InetSocketAddress remote = (InetSocketAddress) at;
        return (remote.getAddress() == null ? remote.getHostString() : remote.getAddress().getHostAddress())
            + ":" + remote.getPort();
    }

    @Override
    public String reason(Object lost) throws ReflectiveOperationException {
        for (Field field : DisconnectedScreen.class.getDeclaredFields()) {
            if (field.getType() == Component.class && !Modifier.isStatic(field.getModifiers())) {
                field.setAccessible(true);
                String said = String.valueOf(field.get(lost));
                if (said.contains("key='")) {
                    return said;
                }
            }
        }
        return null;
    }

    @Override
    public String lang() {
        return Minecraft.getInstance().options.languageCode;
    }

    @Override
    public void show(Object screen) {
        Minecraft.getInstance().setScreen((Screen) screen);
    }

    @Override
    public Object say(String title, String body, String button) throws ReflectiveOperationException {
        for (Constructor<?> made : DisconnectedScreen.class.getConstructors()) {
            Class<?>[] takes = made.getParameterTypes();
            if (takes.length == 3 && takes[0] == Screen.class && takes[2] == Component.class) {
                Object words = takes[1] == String.class ? title : ShotLine.component(title);
                Screen screen = (Screen) made.newInstance(menu(), words, ShotLine.component(body));
                show(screen);
                InviteMenu.rename(screen, button);
                return screen;
            }
        }
        throw new NoSuchMethodException("lost screen");
    }

    @Override
    public void join(String address) throws ReflectiveOperationException {
        Minecraft game = Minecraft.getInstance();
        int colon = address.lastIndexOf(':');
        // Up to 1.16.5 the screen joins as it is made.
        for (Constructor<?> made : ConnectScreen.class.getConstructors()) {
            Class<?>[] takes = made.getParameterTypes();
            if (takes.length == 4 && takes[0] == Screen.class && takes[1] == Minecraft.class
                    && takes[2] == String.class && takes[3] == int.class) {
                show(made.newInstance(menu(), game, address.substring(0, colon),
                    Integer.parseInt(address.substring(colon + 1))));
                return;
            }
        }
        for (Method method : ConnectScreen.class.getDeclaredMethods()) {
            Class<?>[] takes = method.getParameterTypes();
            if (Modifier.isStatic(method.getModifiers()) && takes.length >= 4 && takes.length <= 5
                    && takes[0] == Screen.class && takes[1] == Minecraft.class && takes[3] == ServerData.class) {
                method.setAccessible(true);
                Object at = parsed(takes[2], address);
                if (takes.length == 4) {
                    method.invoke(null, menu(), game, at, server);
                } else {
                    method.invoke(null, menu(), game, at, server, false);
                }
                return;
            }
        }
        throw new NoSuchMethodException("connect");
    }

    private static Object parsed(Class<?> type, String address) throws ReflectiveOperationException {
        for (Method method : type.getDeclaredMethods()) {
            Class<?>[] takes = method.getParameterTypes();
            if (Modifier.isStatic(method.getModifiers()) && Modifier.isPublic(method.getModifiers())
                    && method.getReturnType() == type && takes.length == 1 && takes[0] == String.class) {
                return method.invoke(null, address);
            }
        }
        throw new NoSuchMethodException("server address");
    }

    private static Screen menu() {
        return new JoinMultiplayerScreen(new TitleScreen());
    }
}
