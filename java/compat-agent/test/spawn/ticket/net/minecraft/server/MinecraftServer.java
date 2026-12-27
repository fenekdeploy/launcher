package net.minecraft.server;

/** Stands in for the server class of 1.14 to 1.20.4: a ticket at the spawn and a wait. */
public final class MinecraftServer {
    enum Unit { INSTANCE }

    interface Listeners {
        String create(int radius);
    }

    static final class Chunks {
        int ticking;

        void add(String type, String at, int radius, Object unit) {
            ticking = (2 * radius - 1) * (2 * radius - 1);
            System.out.println(type + " +" + radius);
        }

        void remove(String type, String at, int radius, Object unit) {
            System.out.println(type + " -" + radius);
        }

        /** One more chunk than the ticket's, which another ticket keeps. */
        int ticking() {
            return ticking + World.OTHER;
        }
    }

    /** Stands in for the world's class, which moves the ticket with its spawn. */
    static final class World {
        static int OTHER;

        static void spawn(Chunks chunks) {
            chunks.remove("moved", "old", 11, Unit.INSTANCE);
            chunks.add("moved", "new", 11, Unit.INSTANCE);
        }
    }

    static void prepare(Chunks chunks) {
        chunks.add("spawn", "0", 11, Unit.INSTANCE);
        int waited = 0;
        while (chunks.ticking() != 441) {
            if (++waited > 3) {
                System.out.println("stuck");
                return;
            }
        }
        System.out.println("ready");
    }

    static void listen(Listeners listeners) {
        System.out.println(listeners.create(11));
    }

    public static void main(String[] args) {
        World.OTHER = args.length;
        listen(radius -> "progress " + radius);
        Chunks chunks = new Chunks();
        World.spawn(chunks);
        prepare(chunks);
    }
}
