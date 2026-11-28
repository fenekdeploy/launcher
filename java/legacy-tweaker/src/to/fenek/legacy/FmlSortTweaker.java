package to.fenek.legacy;

import java.io.File;
import java.util.List;

import net.minecraft.launchwrapper.ITweaker;
import net.minecraft.launchwrapper.Launch;
import net.minecraft.launchwrapper.LaunchClassLoader;

/**
 * Lets Forge 1.7 start on Java 8 from update 20, named after Forge's own tweaker.
 *
 * <p>Forge's next round of tweakers sorts launchwrapper's list of tweakers while
 * launchwrapper walks it ({@code CoreModManager.sortTweakList}). Java 7's sort wrote
 * the list in place; Java 8's counts as a change of the list, and launchwrapper
 * stops with a {@code ConcurrentModificationException}. Forge's first builds for 1.7.2
 * and 1.7.10 do this. This tweaker only names {@link FmlSortedTweaker} for that next
 * round, after Forge's own; anything unexpected leaves Forge's behaviour.
 */
public final class FmlSortTweaker implements ITweaker {
    @Override
    @SuppressWarnings("unchecked")
    public void acceptOptions(List<String> args, File gameDir, File assetsDir, String profile) {
        try {
            Object names = Launch.blackboard.get("TweakClasses");
            if (names instanceof List
                    && ((List<String>) names).contains(FmlSortedTweaker.FORGE_SORTING)) {
                ((List<String>) names).add(FmlSortedTweaker.class.getName());
            }
        } catch (RuntimeException | LinkageError e) {
            System.out.println("Launcher: Forge's tweakers left as they are: " + e.getClass().getName());
        }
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
