package to.fenek.skins.game;

import to.fenek.skins.probe.Probe;
import to.fenek.skins.rejoin.RejoinWatch;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import java.util.function.Consumer;
import java.util.function.Supplier;
import net.minecraft.client.Minecraft;
// GuiConnecting is in the one package up to 1.12.2 and in the other on 1.13.2.
import net.minecraft.client.gui.*;
import net.minecraft.client.multiplayer.*;
import net.minecraft.client.network.NetHandlerPlayClient;
import net.minecraft.network.NetworkManager;

/**
 * What {@link RejoinWatch} asks of the game from 1.7.10 to 1.13.2. What these releases name in
 * two ways is found by its type.
 */
final class RestartWatch implements RejoinWatch.Game {
    private final Supplier<Minecraft> client;
    private final Consumer<Runnable> later;

    /** {@code later} runs a task on the client's thread. */
    RestartWatch(Supplier<Minecraft> client, Consumer<Runnable> later) {
        this.client = client;
        this.later = later;
    }

    @Override
    public void later(Runnable task) {
        if (client.get() != null) {
            later.accept(task);
        }
    }

    @Override
    public Object screen() {
        return client.get().currentScreen;
    }

    @Override
    public RejoinWatch.Kind kind(Object screen) {
        if (screen instanceof GuiDisconnected) {
            return RejoinWatch.Kind.LOST;
        }
        return screen instanceof GuiMainMenu || screen instanceof GuiMultiplayer
            ? RejoinWatch.Kind.MENU : RejoinWatch.Kind.OTHER;
    }

    @Override
    public boolean inWorld() {
        return Probe.held(client.get(), WorldClient.class) != null;
    }

    @Override
    public String address() {
        try {
            SocketAddress at = RejoinWatch.given(RejoinWatch.given(
                RejoinWatch.given(client.get(), NetHandlerPlayClient.class), NetworkManager.class), SocketAddress.class);
            if (!(at instanceof InetSocketAddress)) {
                // The game's own server.
                return at == null ? null : "";
            }
            InetSocketAddress remote = (InetSocketAddress) at;
            return (remote.getAddress() == null ? remote.getHostString() : remote.getAddress().getHostAddress())
                + ":" + remote.getPort();
        } catch (ReflectiveOperationException e) {
            return null;
        }
    }

    @Override
    public String reason(Object lost) throws ReflectiveOperationException {
        for (Field field : GuiDisconnected.class.getDeclaredFields()) {
            if (!field.getType().isPrimitive() && !Modifier.isStatic(field.getModifiers())) {
                field.setAccessible(true);
                String said = String.valueOf(field.get(lost));
                if (RejoinWatch.key(said) != null) {
                    return said;
                }
            }
        }
        return null;
    }

    @Override
    public String lang() {
        return SafeLine.lang();
    }

    @Override
    public void show(Object screen) {
        client.get().displayGuiScreen((GuiScreen) screen);
    }

    @Override
    public Object say(String title, String body, String button) throws ReflectiveOperationException {
        for (Constructor<?> made : GuiDisconnected.class.getConstructors()) {
            Class<?>[] takes = made.getParameterTypes();
            if (takes.length == 3 && takes[0] == GuiScreen.class && takes[1] == String.class) {
                GuiScreen screen = (GuiScreen) made.newInstance(menu(), title, SafeLine.words(body));
                show(screen);
                InviteMenu.rename(screen, button);
                return screen;
            }
        }
        throw new NoSuchMethodException("lost screen");
    }

    @Override
    public void join(String address) {
        int colon = address.lastIndexOf(':');
        show(new GuiConnecting(menu(), client.get(), address.substring(0, colon),
            Integer.parseInt(address.substring(colon + 1))));
    }

    private static GuiScreen menu() {
        return new GuiMultiplayer(new GuiMainMenu());
    }
}
