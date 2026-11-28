package net.labymod.accountmanager;

/**
 * Stands in for LabyMod's account manager, in a library jar beside the core: the guard
 * must find its patch point there and empty it.
 */
public class AccountManager {
    public static void registerMinecraftStorages() {
        System.out.println("launcher storages read");
    }
}
