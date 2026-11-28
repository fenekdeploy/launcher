package to.fenek.skins.guard;

import java.util.Collections;
import java.util.List;
import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import net.fabricmc.loader.api.FabricLoader;
import net.fabricmc.loader.api.MappingResolver;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.tree.AbstractInsnNode;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;
import org.spongepowered.asm.mixin.extensibility.IMixinConfigPlugin;
import org.spongepowered.asm.mixin.extensibility.IMixinInfo;

/**
 * The guard's Mixin config in the Fabric jar for 1.15.2 to 1.20.1, on only with
 * {@code -Dfenekskins.guard}. The entity's and the item's Mixins fit 1.16 on as they
 * are: their methods keep their intermediary names. A block entity ticks in a chunk's
 * bound ticker from 1.17 ({@code GuardBlockEntityMixin}); before, the level ticks each
 * tickable block entity itself, a type gone by 1.20.1, so there the call in
 * {@code Level.tickBlockEntities} is sent through {@link
 * to.fenek.skins.game.TickableGuard} instead. 1.15 has no dimension key for the
 * guard's record: nothing applies there.
 */
public final class FabricGuardPlugin implements IMixinConfigPlugin {
    private static final String LEVEL = "net.minecraft.class_1937";
    private static final String TICK_BLOCK_ENTITIES = "method_18471";
    private static final String TICKABLE = "net.minecraft.class_3000";
    private static final String TICKABLE_TICK = "method_16896";
    private static final String HOOK = "to/fenek/skins/game/TickableGuard";

    /** The game's minor release number (16 for 1.16.5), or -1 when unknown. */
    private final int minor = minor();

    private static int minor() {
        String version = FabricLoader.getInstance().getModContainer("minecraft")
            .map(c -> c.getMetadata().getVersion().getFriendlyString())
            .orElse("");
        Matcher m = Pattern.compile("^1\\.(\\d{1,3})(?:\\D|$)").matcher(version);
        return m.find() ? Integer.parseInt(m.group(1)) : -1;
    }

    private boolean ticksItself() {
        return minor == 16;
    }

    @Override
    public void onLoad(String mixinPackage) {}

    @Override
    public String getRefMapperConfig() {
        return null;
    }

    @Override
    public boolean shouldApplyMixin(String targetClassName, String mixinClassName) {
        return minor >= 16 && Guard.on();
    }

    @Override
    public void acceptTargets(Set<String> myTargets, Set<String> otherTargets) {}

    @Override
    public List<String> getMixins() {
        return minor >= 17 ? Collections.singletonList("GuardBlockEntityMixin") : null;
    }

    @Override
    public void preApply(String targetClassName, ClassNode targetClass, String mixinClassName, IMixinInfo mixinInfo) {}

    @Override
    public void postApply(String targetClassName, ClassNode targetClass, String mixinClassName, IMixinInfo mixinInfo) {
        if (!ticksItself() || !Guard.on() || !mixinClassName.endsWith(".GuardEntityMixin")) {
            return;
        }
        MappingResolver names = FabricLoader.getInstance().getMappingResolver();
        if (!targetClassName.equals(names.mapClassName("intermediary", LEVEL))) {
            return;
        }
        String method = names.mapMethodName("intermediary", LEVEL, TICK_BLOCK_ENTITIES, "()V");
        String tickable = names.mapClassName("intermediary", TICKABLE).replace('.', '/');
        String tick = names.mapMethodName("intermediary", TICKABLE, TICKABLE_TICK, "()V");
        int swapped = 0;
        for (MethodNode m : targetClass.methods) {
            if (!m.name.equals(method) || !m.desc.equals("()V")) {
                continue;
            }
            for (AbstractInsnNode insn : m.instructions.toArray()) {
                if (insn instanceof MethodInsnNode && insn.getOpcode() == Opcodes.INVOKEINTERFACE) {
                    MethodInsnNode call = (MethodInsnNode) insn;
                    if (call.owner.equals(tickable) && call.name.equals(tick) && call.desc.equals("()V")) {
                        m.instructions.set(call,
                            new MethodInsnNode(Opcodes.INVOKESTATIC, HOOK, "block", "(Ljava/lang/Object;)V", false));
                        swapped++;
                    }
                }
            }
        }
        if (swapped == 0) {
            // The same as a Mixin that found nothing to change: the guard can't keep its word.
            throw new IllegalStateException("The guard found no block entity tick in the level");
        }
    }
}
