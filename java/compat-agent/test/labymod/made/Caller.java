package made;

/** Asks the launcher's own agent for something after the game started. */
public final class Caller {
    public static void run() {
        for (String option : new String[] {"/none/opengl32.dll", "labymod=/none"}) {
            try {
                Class.forName("to.fenek.compat.Agent").getMethod("premain", String.class)
                        .invoke(null, option);
                System.out.println("agent took an option");
            } catch (java.lang.reflect.InvocationTargetException e) {
                System.out.println("agent refused: " + e.getCause().getClass().getSimpleName());
            } catch (ReflectiveOperationException e) {
                System.out.println("no agent");
            }
        }
        try {
            Namer.run();
            System.out.println("agent named");
        } catch (Throwable e) {
            System.out.println("agent's namer refused: " + e.getClass().getSimpleName());
        }
    }
}
