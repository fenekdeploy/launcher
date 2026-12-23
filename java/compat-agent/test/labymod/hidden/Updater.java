package hidden;

import java.util.concurrent.atomic.AtomicIntegerFieldUpdater;

/** The bytes of a hidden class that changes a field by name through an updater. */
public class Updater {
    volatile int count;

    public static void run() {
        AtomicIntegerFieldUpdater.newUpdater(Updater.class, "count").set(new Updater(), 1);
        System.out.println("hidden updater ran");
    }
}
