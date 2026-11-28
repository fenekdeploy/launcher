package net.minecraft.client;

/** A stand-in for the resource thread: the addresses as the games hold them, in this class. */
public class Resources {
    public String list() {
        return "http://www.minecraft.net/resources/";
    }

    public String store() {
        return "http://s3.amazonaws.com/MinecraftResources/";
    }
}
