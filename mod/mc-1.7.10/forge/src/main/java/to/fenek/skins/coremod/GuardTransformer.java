package to.fenek.skins.coremod;

import java.util.Arrays;
import java.util.List;
import net.minecraft.launchwrapper.IClassTransformer;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.tree.AbstractInsnNode;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;

/**
 * "Stop the broken thing" ({@code Guard}) on Forge 1.7.10 to 1.12.2, which have no
 * Mixin: in the world's {@code updateEntities} each entity's and each block entity's tick,
 * and in the player's inventory each item's, is called through {@code GuardHooks} instead,
 * with the same arguments on the stack. Only call sites are swapped, never a branch added,
 * so the stack map frames stay valid. Methods are matched by their MCP name (development)
 * or SRG name (a released game); a block entity ticks through {@code ITickable} (1.8.9 on)
 * or its own {@code updateEntity} (1.7.10).
 *
 * <p>Nothing changes unless the launcher turned the guard on ({@code -Dfenekskins.guard}):
 * the property is read here rather than through {@code Guard}, which the game's class
 * loader loads for the hooks.
 */
public final class GuardTransformer implements IClassTransformer {
    private static final String HOOKS = "to/fenek/skins/game/GuardHooks";
    private static final String OBJECT = "Ljava/lang/Object;";
    private static final String WORLD = "net.minecraft.world.World";
    private static final String INVENTORY = "net.minecraft.entity.player.InventoryPlayer";
    private static final List<String> UPDATE_ENTITIES = Arrays.asList("updateEntities", "func_72939_s");
    private static final List<String> UPDATE_ENTITY = Arrays.asList("updateEntity", "func_72870_g");
    private static final List<String> TICKABLE_UPDATE = Arrays.asList("update", "func_73660_a");
    private static final List<String> TILE_UPDATE = Arrays.asList("updateEntity", "func_145845_h");
    private static final List<String> DECREMENT = Arrays.asList("decrementAnimations", "func_70429_k");
    private static final List<String> ANIMATION = Arrays.asList("updateAnimation", "func_77945_a");
    private static final String ENTITY_DESC = "(Lnet/minecraft/entity/Entity;)V";
    private static final String ANIMATION_DESC = "(Lnet/minecraft/world/World;Lnet/minecraft/entity/Entity;IZ)V";

    @Override
    public byte[] transform(String name, String transformedName, byte[] basicClass) {
        if (basicClass == null || !(WORLD.equals(transformedName) || INVENTORY.equals(transformedName)) || !on()) {
            return basicClass;
        }
        ClassNode node = new ClassNode();
        new ClassReader(basicClass).accept(node, 0);
        int swapped = WORLD.equals(transformedName) ? world(node) : inventory(node);
        if (swapped == 0) {
            return basicClass;
        }
        ClassWriter writer = new ClassWriter(0);
        node.accept(writer);
        return writer.toByteArray();
    }

    /** Whether the launcher turned the guard on: the same test as {@code Guard.from}. */
    static boolean on() {
        String raw = System.getProperty("fenekskins.guard");
        return raw != null && !raw.isEmpty() && raw.length() <= 4096 && raw.indexOf('\0') < 0;
    }

    static int world(ClassNode node) {
        int swapped = 0;
        // Forge 1.8.9's ASM has no generic types: its node.methods is a raw List.
        for (Object member : node.methods) {
            MethodNode method = (MethodNode) member;
            if (!UPDATE_ENTITIES.contains(method.name) || !"()V".equals(method.desc)) {
                continue;
            }
            for (AbstractInsnNode insn : method.instructions.toArray()) {
                if (!(insn instanceof MethodInsnNode)) {
                    continue;
                }
                MethodInsnNode call = (MethodInsnNode) insn;
                if (call.getOpcode() == Opcodes.INVOKEVIRTUAL && UPDATE_ENTITY.contains(call.name)
                        && ENTITY_DESC.equals(call.desc)) {
                    // [world, entity] → GuardHooks.entity(world, entity)
                    swap(method, call, "entity", "(" + OBJECT + OBJECT + ")V");
                    swapped++;
                } else if (call.getOpcode() == Opcodes.INVOKEINTERFACE && TICKABLE_UPDATE.contains(call.name)
                        && "()V".equals(call.desc) && call.owner.endsWith("/ITickable")) {
                    // [tickable] → GuardHooks.block(tickable)
                    swap(method, call, "block", "(" + OBJECT + ")V");
                    swapped++;
                } else if (call.getOpcode() == Opcodes.INVOKEVIRTUAL && TILE_UPDATE.contains(call.name)
                        && "()V".equals(call.desc) && "net/minecraft/tileentity/TileEntity".equals(call.owner)) {
                    swap(method, call, "block", "(" + OBJECT + ")V");
                    swapped++;
                }
            }
        }
        return swapped;
    }

    static int inventory(ClassNode node) {
        int swapped = 0;
        for (Object member : node.methods) {
            MethodNode method = (MethodNode) member;
            if (!DECREMENT.contains(method.name) || !"()V".equals(method.desc)) {
                continue;
            }
            for (AbstractInsnNode insn : method.instructions.toArray()) {
                if (insn instanceof MethodInsnNode && insn.getOpcode() == Opcodes.INVOKEVIRTUAL
                        && ANIMATION.contains(((MethodInsnNode) insn).name)
                        && ANIMATION_DESC.equals(((MethodInsnNode) insn).desc)) {
                    // [stack, world, holder, slot, selected] → GuardHooks.item(...)
                    swap(method, (MethodInsnNode) insn, "item", "(" + OBJECT + OBJECT + OBJECT + "IZ)V");
                    swapped++;
                }
            }
        }
        return swapped;
    }

    private static void swap(MethodNode method, MethodInsnNode call, String hook, String desc) {
        method.instructions.set(call, new MethodInsnNode(Opcodes.INVOKESTATIC, HOOKS, hook, desc, false));
    }
}
