package net.fabricmc.api;

/** Stand-in of Fabric Loader's type of the same name, for compiling only. */
public interface DedicatedServerModInitializer {
    void onInitializeServer();
}
