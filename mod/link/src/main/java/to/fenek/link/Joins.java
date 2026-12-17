package to.fenek.link;

import java.lang.reflect.Field;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Consumer;

/**
 * The hint at the door: when a player joins, the server reads what their game
 * told it (its brand and, from 26.4, its mod list) and turns them away with the missing
 * mods' names and the server's play link, where {@link Gate} is sure they lack mods. The
 * loaders and the game are reached only by reflection, by the game's own names (26.x
 * runs unobfuscated); anything not found leaves every player in, as before.
 */
final class Joins {
    private static final String LOG = "[Fenek Link] ";
    private static volatile Need need;
    private static volatile boolean warned;

    private Joins() {}

    /** The catalog's latest answer, once the pack of the sent list is made. */
    static void take(Need answer) {
        need = answer;
    }

    /** Fabric: Fabric API's join event, when the server has Fabric API. */
    static void fabric() {
        try {
            Class<?> events = Class.forName("net.fabricmc.fabric.api.networking.v1.ServerPlayConnectionEvents");
            Class<?> join = Class.forName("net.fabricmc.fabric.api.networking.v1.ServerPlayConnectionEvents$Join");
            Object event = events.getField("JOIN").get(null);
            InvocationHandler handler = new InvocationHandler() {
                @Override
                public Object invoke(Object proxy, Method method, Object[] args) {
                    if ("onPlayReady".equals(method.getName()) && args != null && args.length > 0) {
                        check(args[0]);
                        return null;
                    }
                    return plain(proxy, method, args);
                }
            };
            Object listener = Proxy.newProxyInstance(join.getClassLoader(), new Class<?>[] {join}, handler);
            // The event is of Fabric API's own non-public class: its method as `Event` declares it.
            FabricEntry.method(event, "register", Object.class).invoke(event, listener);
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            System.out.println(LOG + "no Fabric API: players are not told what mods they lack");
        }
    }

    /** NeoForge: its game bus's player login event. */
    static void neoforge() {
        try {
            Class<?> forge = Class.forName("net.neoforged.neoforge.common.NeoForge");
            Class<?> loggedIn = Class.forName("net.neoforged.neoforge.event.entity.player.PlayerEvent$PlayerLoggedInEvent");
            Object bus = forge.getField("EVENT_BUS").get(null);
            Consumer<Object> listener = new Consumer<Object>() {
                @Override
                public void accept(Object event) {
                    try {
                        Object player = event.getClass().getMethod("getEntity").invoke(event);
                        check(player.getClass().getField("connection").get(player));
                    } catch (ReflectiveOperationException | RuntimeException e) {
                        quiet(e);
                    }
                }
            };
            FabricEntry.method(bus, "addListener", Class.class, Consumer.class).invoke(bus, loggedIn, listener);
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            System.out.println(LOG + "players are not told what mods they lack on this NeoForge");
        }
    }

    /** One joining player's connection (the game's `ServerGamePacketListenerImpl`). */
    static void check(Object connection) {
        Need now = need;
        if (now == null || !now.ready || now.mods.isEmpty() || connection == null) return;
        try {
            Object info = FabricEntry.method(connection, "debugInfo").invoke(connection);
            String brand = (String) field(info, "brand");
            Set<String> entries = new HashSet<>();
            Object properties = field(info, "modProperties");
            if (properties instanceof Map) {
                for (Object key : ((Map<?, ?>) properties).keySet()) {
                    Object mod = FabricEntry.method(key, "mod").invoke(key);
                    entries.add(String.valueOf(mod));
                }
            }
            List<Need.Mod> missing = Gate.missing(brand, entries, now.mods);
            if (missing.isEmpty()) return;
            Object player = connection.getClass().getField("player").get(connection);
            Object client = FabricEntry.method(player, "clientInformation").invoke(player);
            String language = (String) FabricEntry.method(client, "language").invoke(client);
            String text = Hint.text(language, missing, now.play);
            Class<?> component = Class.forName(
                    "net.minecraft.network.chat.Component", true, connection.getClass().getClassLoader());
            Object words = component.getMethod("literal", String.class).invoke(null, text);
            connection.getClass().getMethod("disconnect", component).invoke(connection, words);
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            quiet(e);
        }
    }

    private static Object field(Object target, String name) throws ReflectiveOperationException {
        Field field = target.getClass().getDeclaredField(name);
        field.setAccessible(true);
        return field.get(target);
    }

    private static void quiet(Throwable e) {
        if (warned) return;
        warned = true;
        System.out.println(LOG + "a player's mods could not be read (" + e.getClass().getSimpleName() + ")");
    }

    /** Object's own methods on a proxy. */
    private static Object plain(Object proxy, Method method, Object[] args) {
        switch (method.getName()) {
            case "equals":
                return args != null && args.length == 1 && proxy == args[0];
            case "hashCode":
                return System.identityHashCode(proxy);
            case "toString":
                return "Fenek Link join hint";
            default:
                return null;
        }
    }
}
