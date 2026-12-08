package cpw.mods.fml.common.launcher;

import java.io.File;
import java.util.List;

import cpw.mods.fml.relauncher.CoreModManager;
import net.minecraft.launchwrapper.ITweaker;
import net.minecraft.launchwrapper.Launch;
import net.minecraft.launchwrapper.LaunchClassLoader;

/** A stand-in for Forge 1.7's sorting tweaker, as its first 1.7.2 and 1.7.10 builds have it. */
public class FMLInjectionAndSortingTweaker implements ITweaker {
    private boolean run;

    public FMLInjectionAndSortingTweaker() {
        CoreModManager.injectCoreModTweaks(this);
        run = false;
    }

    @SuppressWarnings("unchecked")
    public void acceptOptions(List<String> args, File gameDir, File assetsDir, String profile) {
        if (!run) {
            CoreModManager.sortTweakList();
            ((List<String>) Launch.blackboard.get("TweakClasses"))
                    .add("cpw.mods.fml.common.launcher.TerminalTweaker");
        }
        run = true;
    }

    public void injectIntoClassLoader(LaunchClassLoader classLoader) {
    }

    public String getLaunchTarget() {
        return "";
    }

    public String[] getLaunchArguments() {
        return new String[0];
    }
}
