package net.labymod.core.main;

/** Stands in for LabyMod's class: the guard must empty applyStagedUpdates. */
public class AssetLoader {
    public void applyStagedUpdates() {
        System.out.println("staged updates applied");
    }

    public static void main(String[] args) throws Exception {
        new AssetLoader().applyStagedUpdates();
        System.out.println("core ran");
        try {
            Class.forName("net.labymod.accountmanager.AccountManager")
                    .getMethod("registerMinecraftStorages").invoke(null);
        } catch (ClassNotFoundException e) {
            System.out.println("no account manager");
        }
        // LabyMod writes an addon remapped for the game while it runs: a copy made now.
        String from = System.getProperty("test.remapfrom");
        String to = System.getProperty("test.remapto");
        if (from != null && to != null) {
            java.nio.file.Path target = java.nio.file.Paths.get(to);
            java.nio.file.Files.createDirectories(target.getParent());
            java.nio.file.Files.copy(java.nio.file.Paths.get(from), target);
        }
        // Other code of the game may lock a jar before the guard first checks it.
        String locked = System.getProperty("test.locked");
        java.nio.channels.FileChannel lock = locked == null ? null
                : java.nio.channels.FileChannel.open(java.nio.file.Paths.get(locked));
        if (lock != null) {
            lock.lock(0, Long.MAX_VALUE, true);
        }
        for (String jar : args) {
            java.net.URLClassLoader loader = new java.net.URLClassLoader(
                    new java.net.URL[] {new java.io.File(jar).toURI().toURL()},
                    AssetLoader.class.getClassLoader());
            try {
                loader.loadClass("addon.Addon").getMethod("run").invoke(null);
            } catch (Throwable e) {
                System.out.println("addon not loaded: " + e.getClass().getSimpleName());
            }
        }
    }
}
