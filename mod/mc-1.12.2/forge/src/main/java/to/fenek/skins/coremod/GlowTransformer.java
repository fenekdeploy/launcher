package to.fenek.skins.coremod;

import net.minecraft.launchwrapper.IClassTransformer;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.tree.AbstractInsnNode;
import java.util.ArrayList;
import java.util.List;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.FrameNode;
import org.objectweb.asm.tree.InsnList;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;
import org.objectweb.asm.tree.VarInsnNode;

/**
 * What glows in the dark: the cape layer's draw of the cape becomes
 * {@code GlowLayer.cape}, which draws it as always and then its glow. The player's own glow
 * is a layer Forge's entry point adds. A call is swapped for another, no branch added, so
 * the stack map frames stay valid. Methods are matched by their MCP name (development) or
 * SRG name (a released game).
 */
public final class GlowTransformer implements IClassTransformer {
    private static final String TARGET = "net.minecraft.client.renderer.entity.layers.LayerCape";
    private static final String MODEL = "net/minecraft/client/model/ModelPlayer";
    private static final String PLAYER = "Lnet/minecraft/client/entity/AbstractClientPlayer;";
    private static final String GLOW = "to/fenek/skins/game/GlowLayer";

    @Override
    public byte[] transform(String name, String transformedName, byte[] basicClass) {
        if (basicClass == null || !TARGET.equals(transformedName)) {
            return basicClass;
        }
        ClassNode node = new ClassNode();
        new ClassReader(basicClass).accept(node, ClassReader.EXPAND_FRAMES);
        boolean changed = false;
        // Forge 1.8.9's ASM has no generic types: its lists are raw.
        for (Object member : node.methods) {
            MethodNode method = (MethodNode) member;
            // The draw for a player: its first argument is the player.
            if (!method.desc.startsWith("(" + PLAYER)) {
                continue;
            }
            int swapped = 0;
            for (AbstractInsnNode insn : method.instructions.toArray()) {
                if (insn.getOpcode() != Opcodes.INVOKEVIRTUAL) {
                    continue;
                }
                MethodInsnNode call = (MethodInsnNode) insn;
                if (!call.owner.equals(MODEL) || !call.desc.equals("(F)V")
                        || !(call.name.equals("renderCape") || call.name.equals("func_178728_c"))) {
                    continue;
                }
                InsnList hook = new InsnList();
                hook.add(new VarInsnNode(Opcodes.ALOAD, 1));
                hook.add(new MethodInsnNode(Opcodes.INVOKESTATIC, GLOW, "cape", "(L" + MODEL + ";F" + PLAYER + ")V",
                        false));
                method.instructions.insertBefore(insn, hook);
                method.instructions.remove(insn);
                method.maxStack += 1;
                keepPlayer(method);
                swapped++;
            }
            if (swapped > 0) {
                changed = true;
                // How fast the player walks and its age, while the arguments are all still there.
                InsnList moves = new InsnList();
                moves.add(new VarInsnNode(Opcodes.FLOAD, 3));
                moves.add(new VarInsnNode(Opcodes.FLOAD, 5));
                moves.add(new MethodInsnNode(Opcodes.INVOKESTATIC, GLOW, "moves", "(FF)V", false));
                method.instructions.insert(moves);
                method.maxStack = Math.max(method.maxStack, 2);
            }
        }
        if (!changed) {
            return basicClass;
        }
        ClassWriter writer = new ClassWriter(0);
        node.accept(writer);
        return writer.toByteArray();
    }

    /**
     * The method's stack map frames with the player, where a frame dropped it: the game's code
     * stops listing an argument once it no longer reads it, and the hook loads it there. It
     * is never stored over, so it is still there.
     */
    @SuppressWarnings({"unchecked", "rawtypes"})
    private static void keepPlayer(MethodNode method) {
        for (AbstractInsnNode insn : method.instructions.toArray()) {
            if (!(insn instanceof FrameNode) || ((FrameNode) insn).type != Opcodes.F_NEW) {
                continue;
            }
            FrameNode frame = (FrameNode) insn;
            List locals = frame.local == null ? new ArrayList() : new ArrayList(frame.local);
            while (locals.size() < 2) {
                locals.add(Opcodes.TOP);
            }
            if (locals.get(1) == Opcodes.TOP) {
                locals.set(1, PLAYER.substring(1, PLAYER.length() - 1));
            }
            frame.local = locals;
        }
    }
}
