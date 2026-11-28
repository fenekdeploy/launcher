package cpw.mods.fml.relauncher;

import java.util.Collections;
import java.util.Comparator;
import java.util.List;

import net.minecraft.launchwrapper.ITweaker;
import net.minecraft.launchwrapper.Launch;

/** A stand-in for Forge 1.7's core mod manager: it sorts launchwrapper's tweakers in place. */
public class CoreModManager {
    @SuppressWarnings("unchecked")
    public static void injectCoreModTweaks(ITweaker sorting) {
        ((List<ITweaker>) Launch.blackboard.get("Tweaks")).add(0, sorting);
    }

    @SuppressWarnings("unchecked")
    public static void sortTweakList() {
        Collections.sort((List<ITweaker>) Launch.blackboard.get("Tweaks"), new Comparator<ITweaker>() {
            public int compare(ITweaker a, ITweaker b) {
                return a.getClass().getName().compareTo(b.getClass().getName());
            }
        });
        System.out.println("Forge stand-in: tweakers sorted");
    }
}
