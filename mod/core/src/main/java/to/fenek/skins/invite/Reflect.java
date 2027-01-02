package to.fenek.skins.invite;

import io.netty.channel.Channel;
import io.netty.channel.ChannelFuture;
import io.netty.channel.ServerChannel;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * The game's objects found by the types of their fields, never by name, so the same code
 * runs on every release and under every mapping: a connection's netty {@link Channel}, the
 * listener's server, bound ports and connections.
 */
final class Reflect {
    /** Class → the fields that lead from it to its channel (empty: none). */
    private static final Map<Class<?>, Field[]> CHANNELS = new ConcurrentHashMap<>();
    private static final Field[] NONE = new Field[0];

    private Reflect() {}

    /** The channel this object holds, directly or in one of its fields (a listener's connection). */
    static Channel channel(Object holder) {
        if (holder == null) {
            return null;
        }
        Field[] path = CHANNELS.get(holder.getClass());
        if (path == null) {
            path = path(holder.getClass());
            CHANNELS.put(holder.getClass(), path);
        }
        if (path.length == 0) {
            return null;
        }
        try {
            Object value = holder;
            for (Field field : path) {
                value = value == null ? null : field.get(value);
            }
            return value instanceof Channel ? (Channel) value : null;
        } catch (IllegalAccessException | RuntimeException e) {
            return null;
        }
    }

    private static Field[] path(Class<?> type) {
        for (Field field : fields(type)) {
            if (Channel.class.isAssignableFrom(field.getType())) {
                return new Field[] {field};
            }
        }
        for (Field field : fields(type)) {
            if (game(field.getType())) {
                for (Field inner : fields(field.getType())) {
                    if (Channel.class.isAssignableFrom(inner.getType())) {
                        return new Field[] {field, inner};
                    }
                }
            }
        }
        return NONE;
    }

    /**
     * The nick a login asks for: the listener's one text that is a nick (1.20.2 on), or the
     * name in its profile (Mojang's own library, whose names no mapping changes).
     */
    static String nick(Object login) {
        String nick = null;
        try {
            for (Field field : fields(login.getClass())) {
                Object value = field.get(login);
                String name = value instanceof String ? (String) value
                        : value != null && value.getClass().getName().equals("com.mojang.authlib.GameProfile")
                                ? profile(value) : null;
                if (Invite.hostNick(name)) {
                    if (nick != null && !nick.equals(name)) {
                        return null;
                    }
                    nick = name;
                }
            }
        } catch (ReflectiveOperationException | RuntimeException e) {
            return null;
        }
        return nick;
    }

    private static String profile(Object profile) throws ReflectiveOperationException {
        try {
            return (String) profile.getClass().getMethod("getName").invoke(profile);
        } catch (NoSuchMethodException e) {
            return (String) profile.getClass().getMethod("name").invoke(profile);
        }
    }

    /** The server a connection listener belongs to: its one field of a game type. */
    static Object server(Object listener) {
        try {
            for (Field field : fields(listener.getClass())) {
                if (game(field.getType())) {
                    Object value = field.get(listener);
                    if (value != null) {
                        return value;
                    }
                }
            }
        } catch (IllegalAccessException | RuntimeException e) {
            return null;
        }
        return null;
    }

    /**
     * Whether this listener's bound channels can be read at all: once a world is open the
     * game's in-memory channel is always among them.
     */
    static boolean readable(Object listener) {
        for (Object item : items(listener)) {
            if (item instanceof ChannelFuture) {
                return true;
            }
        }
        return false;
    }

    /**
     * The listener's bound channel that takes connections on this port, or null. Mods keep
     * others there too: Sable binds a UDP channel to the very same address before the game's. The
     * game keeps the channels it has closed, and a new door can get an old one's port.
     */
    static Channel bound(Object listener, int port) {
        for (Object item : items(listener)) {
            if (item instanceof ChannelFuture) {
                Channel channel = ((ChannelFuture) item).channel();
                if (channel instanceof ServerChannel && channel.isOpen() && Door.local(channel) == port) {
                    return channel;
                }
            }
        }
        return null;
    }

    /** The channels of the listener's connections now. */
    static List<Channel> connections(Object listener) {
        List<Channel> channels = new ArrayList<>();
        for (Object item : items(listener)) {
            if (!(item instanceof ChannelFuture)) {
                Channel channel = channel(item);
                if (channel != null) {
                    channels.add(channel);
                }
            }
        }
        return channels;
    }

    /** Everything in the listener's lists, copied under each list's lock as the game takes it. */
    private static List<Object> items(Object listener) {
        List<Object> items = new ArrayList<>();
        if (listener == null) {
            return items;
        }
        try {
            for (Field field : fields(listener.getClass())) {
                if (List.class.isAssignableFrom(field.getType())) {
                    List<?> list = (List<?>) field.get(listener);
                    if (list != null) {
                        synchronized (list) {
                            items.addAll(list);
                        }
                    }
                }
            }
        } catch (IllegalAccessException | RuntimeException e) {
            return items;
        }
        return items;
    }


    /** The instance fields of a class and its superclasses, made accessible. */
    private static List<Field> fields(Class<?> type) {
        List<Field> fields = new ArrayList<>();
        for (Class<?> at = type; at != null && at != Object.class; at = at.getSuperclass()) {
            for (Field field : at.getDeclaredFields()) {
                if (!Modifier.isStatic(field.getModifiers())) {
                    try {
                        field.setAccessible(true);
                        fields.add(field);
                    } catch (RuntimeException e) {
                        // A field of a module that is not open to us is not ours to read.
                    }
                }
            }
        }
        return fields;
    }

    /** A class of the game's (or a loader's), not of the JDK or a library. */
    private static boolean game(Class<?> type) {
        if (type.isPrimitive() || type.isArray() || type.isInterface() || type.isEnum()) {
            return false;
        }
        String name = type.getName();
        return !(name.startsWith("java.") || name.startsWith("javax.") || name.startsWith("jdk.")
                || name.startsWith("sun.") || name.startsWith("io.netty.") || name.startsWith("com.google.")
                || name.startsWith("org.apache.") || name.startsWith("org.slf4j.") || name.startsWith("com.mojang."));
    }
}
