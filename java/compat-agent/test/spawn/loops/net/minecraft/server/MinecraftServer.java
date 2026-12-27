package net.minecraft.server;

/** Stands in for the server class of 1.4 to 1.13.2: two loops over the land. */
public final class MinecraftServer {
    static boolean running() {
        return true;
    }

    public static void main(String[] args) {
        int made = 0;
        for (int x = -192; x <= 192 && running(); x += 16) {
            for (int z = -192; z <= 192 && running(); z += 16) {
                made++;
            }
        }
        System.out.println("made " + made + ", " + made * 100 / 625 + " %");
    }
}
