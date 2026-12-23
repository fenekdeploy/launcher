package hidden;

import java.lang.invoke.MethodHandles;

/** The bytes of a hidden class that reaches a field by name through a variable handle. */
public class Varer {
    static int count = 1;

    public static void run() throws Exception {
        MethodHandles.lookup().findStaticVarHandle(Varer.class, "count", int.class).get();
        System.out.println("hidden variable handle ran");
    }
}
