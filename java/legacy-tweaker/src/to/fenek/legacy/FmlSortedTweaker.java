package to.fenek.legacy;

import java.io.File;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.List;
import java.util.ListIterator;
import java.util.Map;

import net.minecraft.launchwrapper.ITweaker;
import net.minecraft.launchwrapper.Launch;
import net.minecraft.launchwrapper.LaunchClassLoader;

/**
 * Sorts Forge 1.7's tweakers the way Java 7 did, before launchwrapper walks them
 * (see {@link FmlSortTweaker}).
 *
 * <p>Launchwrapper makes every tweaker of a round before it calls any. This one is
 * made last, after Forge's sorting tweaker: it sorts a copy of the list with Forge's
 * own {@code CoreModManager.sortTweakList}, writes the order back element by element
 * (which Java 8 does not count as a change of the list), and marks Forge's tweaker as
 * done, so it does not sort again while the list is walked. Anything unexpected
 * leaves Forge's behaviour.
 */
public final class FmlSortedTweaker implements ITweaker {
    /** Forge's sorting tweaker. */
    static final String FORGE_SORTING = "cpw.mods.fml.common.launcher.FMLInjectionAndSortingTweaker";

    @SuppressWarnings("unchecked")
    public FmlSortedTweaker() {
        Map<String, Object> blackboard = Launch.blackboard;
        Object found = blackboard.get("Tweaks");
        if (!(found instanceof List)) {
            return;
        }
        List<ITweaker> tweaks = (List<ITweaker>) found;
        List<ITweaker> forge = new ArrayList<ITweaker>();
        for (ITweaker tweak : tweaks) {
            if (tweak.getClass().getName().equals(FORGE_SORTING)) {
                forge.add(tweak);
            }
        }
        if (forge.isEmpty()) {
            return;
        }
        try {
            Field run = forge.get(0).getClass().getDeclaredField("run");
            if (run.getType() != boolean.class) {
                return;
            }
            run.setAccessible(true);
            for (ITweaker tweak : forge) {
                if (run.getBoolean(tweak)) {
                    return;
                }
            }
            Class<?> manager = Class.forName(
                    "cpw.mods.fml.relauncher.CoreModManager", false, forge.get(0).getClass().getClassLoader());
            Method sort = manager.getMethod("sortTweakList");
            List<ITweaker> copy = new ArrayList<ITweaker>(tweaks);
            blackboard.put("Tweaks", copy);
            try {
                sort.invoke(null);
            } finally {
                blackboard.put("Tweaks", tweaks);
            }
            if (copy.size() != tweaks.size()) {
                return;
            }
            ListIterator<ITweaker> write = tweaks.listIterator();
            for (ITweaker tweak : copy) {
                write.next();
                write.set(tweak);
            }
            for (ITweaker tweak : forge) {
                run.setBoolean(tweak, true);
            }
            System.out.println("Launcher: Forge's tweakers sorted for Java 8");
        } catch (ReflectiveOperationException | LinkageError | RuntimeException e) {
            System.out.println("Launcher: Forge's tweakers left as they are: " + e.getClass().getName());
        }
    }

    @Override
    public void acceptOptions(List<String> args, File gameDir, File assetsDir, String profile) {
    }

    @Override
    public void injectIntoClassLoader(LaunchClassLoader classLoader) {
    }

    @Override
    public String getLaunchTarget() {
        return null;
    }

    @Override
    public String[] getLaunchArguments() {
        return new String[0];
    }
}
