import java.io.File;

/** A stand-in for Risugami's ModLoader: it finds its own jar as the real one does. */
public class ModLoader {
    public static void init() {
        try {
            File source = new File(ModLoader.class.getProtectionDomain().getCodeSource().getLocation().toURI());
            System.out.println("ModLoader source: " + source.getName());
        } catch (Exception e) {
            System.out.println("ModLoader stopped: " + e);
        }
    }
}
