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
 * What glows in the dark on 1.7.10, which has no render layers: the living
 * renderer's draw of its model becomes {@code GlowLayer.body} and the player renderer's
 * draw of the cape {@code GlowLayer.cape}, which draw as always and then the glow. A call is
 * swapped for another, no branch added, so the stack map frames stay valid. Methods are
 * matched by their MCP name (development) or SRG name (a released game).
 */
public final class GlowTransformer implements IClassTransformer {
    private static final String LIVING = "net.minecraft.client.renderer.entity.RendererLivingEntity";
    private static final String PLAYER_RENDERER = "net.minecraft.client.renderer.entity.RenderPlayer";
    private static final String MODEL = "net/minecraft/client/model/ModelBase";
    private static final String BIPED = "net/minecraft/client/model/ModelBiped";
    private static final String ENTITY = "Lnet/minecraft/entity/Entity;";
    private static final String PLAYER = "Lnet/minecraft/client/entity/AbstractClientPlayer;";
    private static final String GLOW = "to/fenek/skins/game/GlowLayer";

    @Override
    public byte[] transform(String name, String transformedName, byte[] basicClass) {
        if (basicClass == null || !(LIVING.equals(transformedName) || PLAYER_RENDERER.equals(transformedName))) {
            return basicClass;
        }
        boolean living = LIVING.equals(transformedName);
        ClassNode node = new ClassNode();
        new ClassReader(basicClass).accept(node, ClassReader.EXPAND_FRAMES);
        int swapped = 0;
        // Forge 1.7.10's ASM has no generic types: its lists are raw.
        for (Object member : node.methods) {
            MethodNode method = (MethodNode) member;
            swapped += living ? body(method) : cape(method);
        }
        if (swapped == 0) {
            return basicClass;
        }
        ClassWriter writer = new ClassWriter(0);
        node.accept(writer);
        return writer.toByteArray();
    }

    /** In renderModel, the model's draw becomes GlowLayer.body. */
    private static int body(MethodNode method) {
        if (!(method.name.equals("renderModel") || method.name.equals("func_77036_a"))
                || !method.desc.equals("(Lnet/minecraft/entity/EntityLivingBase;FFFFFF)V")) {
            return 0;
        }
        int swapped = 0;
        for (AbstractInsnNode insn : method.instructions.toArray()) {
            if (is(insn, MODEL, "render", "func_78088_a", "(" + ENTITY + "FFFFFF)V")) {
                method.instructions.set(insn, new MethodInsnNode(Opcodes.INVOKESTATIC, GLOW, "body",
                        "(L" + MODEL + ";" + ENTITY + "FFFFFF)V", false));
                swapped++;
            }
        }
        return swapped;
    }

    /** In renderEquippedItems for a player, the cape's draw becomes GlowLayer.cape. */
    private static int cape(MethodNode method) {
        if (!(method.name.equals("renderEquippedItems") || method.name.equals("func_77029_c"))
                || !method.desc.startsWith("(" + PLAYER)) {
            return 0;
        }
        int swapped = 0;
        for (AbstractInsnNode insn : method.instructions.toArray()) {
            if (is(insn, BIPED, "renderCloak", "func_78111_c", "(F)V")) {
                InsnList hook = new InsnList();
                hook.add(new VarInsnNode(Opcodes.ALOAD, 1));
                hook.add(new MethodInsnNode(Opcodes.INVOKESTATIC, GLOW, "cape", "(L" + BIPED + ";F" + PLAYER + ")V",
                        false));
                method.instructions.insertBefore(insn, hook);
                method.instructions.remove(insn);
                method.maxStack += 1;
                keepPlayer(method);
                swapped++;
            }
        }
        if (swapped > 0) {
            // The player and the frame's part of a tick, while the arguments are all still there.
            InsnList moves = new InsnList();
            moves.add(new VarInsnNode(Opcodes.ALOAD, 1));
            moves.add(new VarInsnNode(Opcodes.FLOAD, 2));
            moves.add(new MethodInsnNode(Opcodes.INVOKESTATIC, GLOW, "moves", "(" + PLAYER + "F)V", false));
            method.instructions.insert(moves);
            method.maxStack = Math.max(method.maxStack, 2);
        }
        return swapped;
    }

    private static boolean is(AbstractInsnNode insn, String owner, String mcp, String srg, String desc) {
        if (insn.getOpcode() != Opcodes.INVOKEVIRTUAL) {
            return false;
        }
        MethodInsnNode call = (MethodInsnNode) insn;
        return call.owner.equals(owner) && call.desc.equals(desc) && (call.name.equals(mcp) || call.name.equals(srg));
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
