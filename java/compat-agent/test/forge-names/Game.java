import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;

/** Loads OptiFine's class when asked, then calls what a newer Forge calls while it loads. */
public class Game {
    public static void main(String[] args) throws Exception {
        if (args.length > 0) {
            Class.forName("optifine.OptiFineTransformer");
        }
        Class<?> names = Class.forName("net.minecraft.resources.ResourceLocation");
        say(names, "parse", "a:b");
        say(names, "fromNamespaceAndPath", "a", "b");
        say(names, "withDefaultNamespace", "b");
        say(names, "bySeparator", "a/b", '/');
    }

    private static void say(Class<?> names, String method, Object... with) throws Exception {
        Class<?>[] kinds = new Class<?>[with.length];
        for (int i = 0; i < with.length; i++) {
            kinds[i] = with[i] instanceof Character ? char.class : String.class;
        }
        String said;
        try {
            Method m = names.getMethod(method, kinds);
            said = String.valueOf(m.invoke(null, with));
        } catch (NoSuchMethodException e) {
            said = "missing";
        } catch (InvocationTargetException e) {
            said = "failed " + e.getCause();
        }
        System.out.println(method + " " + said);
    }
}
