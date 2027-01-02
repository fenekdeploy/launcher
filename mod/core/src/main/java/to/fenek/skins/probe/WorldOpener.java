package to.fenek.skins.probe;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.List;

/**
 * Opens a saved world from 1.14 to 1.20.1, whose jars are shared by releases that name and
 * shape the call otherwise: found by its shape, never by name, as {@link Probe} finds the
 * screen.
 *
 * <ul>
 *   <li>1.14 to 1.15.2: the client's {@code (folder, name, settings)}, without settings for
 *       a world that is there;
 *   <li>1.16 to 1.18.2: the client's {@code (folder)};
 *   <li>1.19 on: {@code (screen to come back to, folder)} of an object the client makes.
 * </ul>
 */
public final class WorldOpener {
    private WorldOpener() {}

    /** Call on the client's own thread; throws when no single call fits. */
    public static void open(Object client, Class<?> screen, String folder) throws ReflectiveOperationException {
        List<Method> named = new ArrayList<>();
        List<Method> plain = new ArrayList<>();
        List<Method[]> made = new ArrayList<>();
        for (Method method : calls(client.getClass())) {
            Class<?>[] takes = method.getParameterTypes();
            Class<?> gives = method.getReturnType();
            if (gives == void.class) {
                if (takes.length == 3 && takes[0] == String.class && takes[1] == String.class && !takes[2].isPrimitive()) {
                    named.add(method);
                } else if (takes.length == 1 && takes[0] == String.class) {
                    plain.add(method);
                }
            } else if (takes.length == 0 && !gives.isPrimitive() && !gives.isArray() && !gives.getName().startsWith("java.")) {
                for (Method inner : calls(gives)) {
                    Class<?>[] inside = inner.getParameterTypes();
                    if (inner.getReturnType() == void.class && inside.length == 2 && inside[0] == screen
                        && inside[1] == String.class) {
                        made.add(new Method[] {method, inner});
                    }
                }
            }
        }
        if (named.size() + plain.size() + made.size() != 1) {
            throw new NoSuchMethodException("no single way to open a world");
        }
        try {
            if (!named.isEmpty()) {
                named.get(0).invoke(client, folder, folder, null);
            } else if (!plain.isEmpty()) {
                plain.get(0).invoke(client, folder);
            } else {
                made.get(0)[1].invoke(made.get(0)[0].invoke(client), null, folder);
            }
        } catch (InvocationTargetException e) {
            // The world's own crash, which the game reports as it does any other.
            if (e.getCause() instanceof RuntimeException) {
                throw (RuntimeException) e.getCause();
            }
            if (e.getCause() instanceof Error) {
                throw (Error) e.getCause();
            }
            throw e;
        }
    }

    /** A class's own public methods, without the static, generated and mixed-in ones. */
    private static List<Method> calls(Class<?> type) throws NoSuchMethodException {
        List<Method> out = new ArrayList<>();
        Method[] all;
        try {
            all = type.getDeclaredMethods();
        } catch (LinkageError e) {
            // A class that names one the game does not have.
            throw new NoSuchMethodException("unreadable class");
        }
        for (Method method : all) {
            if (Modifier.isPublic(method.getModifiers()) && !Modifier.isStatic(method.getModifiers())
                && !method.isSynthetic() && method.getName().indexOf('$') < 0) {
                out.add(method);
            }
        }
        return out;
    }
}
