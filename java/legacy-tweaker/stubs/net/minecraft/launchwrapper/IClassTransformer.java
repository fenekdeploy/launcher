package net.minecraft.launchwrapper;

/** Compile-time stand-in for launchwrapper 1.5; the game's own jar is used at run time. */
public interface IClassTransformer {
    byte[] transform(String name, String transformedName, byte[] basicClass);
}
