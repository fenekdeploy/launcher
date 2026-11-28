package cpw.mods.fml.common.launcher;

import java.io.File;
import java.util.List;

import net.minecraft.launchwrapper.ITweaker;
import net.minecraft.launchwrapper.Launch;
import net.minecraft.launchwrapper.LaunchClassLoader;

/** A stand-in for Forge 1.7's tweaker: it names Forge's sorting tweaker for the next round. */
public class FMLTweaker implements ITweaker {
    public void acceptOptions(List<String> args, File gameDir, File assetsDir, String profile) {
    }

    @SuppressWarnings("unchecked")
    public void injectIntoClassLoader(LaunchClassLoader classLoader) {
        ((List<String>) Launch.blackboard.get("TweakClasses"))
                .add("cpw.mods.fml.common.launcher.FMLInjectionAndSortingTweaker");
    }

    public String getLaunchTarget() {
        return "net.minecraft.client.Minecraft";
    }

    public String[] getLaunchArguments() {
        return new String[0];
    }
}
