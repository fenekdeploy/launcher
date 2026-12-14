package hidden;

import java.lang.reflect.Proxy;

/** The bytes of a hidden class that makes a java.beans.EventHandler with its constructor. */
public class HandlerNew {
    public static void run() throws Exception {
        java.beans.EventHandler handler =
                new java.beans.EventHandler(new StringBuilder(), "reverse", null, null);
        Runnable r = (Runnable) Proxy.newProxyInstance(
                Runnable.class.getClassLoader(), new Class<?>[] {Runnable.class}, handler);
        r.run();
        System.out.println("hidden handler made ran");
    }
}
