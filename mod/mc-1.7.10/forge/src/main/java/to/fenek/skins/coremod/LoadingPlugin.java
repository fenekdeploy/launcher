package to.fenek.skins.coremod;

import java.util.Map;
import cpw.mods.fml.relauncher.IFMLLoadingPlugin;

/**
 * FML loads this from the jar manifest before the game starts. It only names the
 * transformers: the skins, and the sound start that Forge's double reload breaks. The
 * mod itself is {@code to.fenek.skins.forge.ForgeEntry}. The sorting index puts the
 * transformers after FML's own, so they see the game's classes with their
 * deobfuscated class names and SRG method names.
 */
@IFMLLoadingPlugin.MCVersion("1.7.10")
@IFMLLoadingPlugin.Name("Fenek Skins")
@IFMLLoadingPlugin.SortingIndex(1001)
@IFMLLoadingPlugin.TransformerExclusions("to.fenek.skins.coremod.")
public final class LoadingPlugin implements IFMLLoadingPlugin {
    @Override
    public String[] getASMTransformerClass() {
        return new String[] {
            "to.fenek.skins.coremod.SkinTransformer", "to.fenek.skins.coremod.SoundTransformer",
            "to.fenek.skins.coremod.ShotTransformer",
            "to.fenek.skins.coremod.GuardTransformer", "to.fenek.skins.coremod.InviteTransformer",
            "to.fenek.skins.coremod.TickTransformer", "to.fenek.skins.coremod.GlowTransformer"
        };
    }

    @Override
    public String getModContainerClass() {
        return null;
    }

    @Override
    public String getSetupClass() {
        return null;
    }

    @Override
    public void injectData(Map<String, Object> data) {}

    @Override
    public String getAccessTransformerClass() {
        return null;
    }
}
