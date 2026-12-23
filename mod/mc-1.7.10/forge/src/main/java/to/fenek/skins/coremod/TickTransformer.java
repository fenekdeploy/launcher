package to.fenek.skins.coremod;

import java.util.Arrays;
import java.util.List;
import net.minecraft.launchwrapper.IClassTransformer;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.tree.ClassNode;

/** The end of each tick of the integrated server, only in 1.7.10: see {@code TickHooks}. */
public final class TickTransformer implements IClassTransformer {
    private static final List<String> TICK = Arrays.asList("tick", "func_71217_p");

    @Override
    public byte[] transform(String name, String transformedName, byte[] basicClass) {
        if (basicClass == null || !"net.minecraft.server.integrated.IntegratedServer".equals(transformedName)) {
            return basicClass;
        }
        ClassNode node = InviteTransformer.read(basicClass);
        if (!InviteTransformer.beforeReturns(node, TICK, "()V", Opcodes.RETURN, 1, "to/fenek/skins/game/TickHooks",
                "ticked", "(Ljava/lang/Object;)V")) {
            return basicClass;
        }
        InviteTransformer.mark(node, "ticked");
        return InviteTransformer.write(node);
    }
}
