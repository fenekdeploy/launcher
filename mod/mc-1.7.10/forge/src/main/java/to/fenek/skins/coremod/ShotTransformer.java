package to.fenek.skins.coremod;

import java.util.Arrays;
import java.util.List;
import net.minecraft.launchwrapper.IClassTransformer;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.Type;
import org.objectweb.asm.tree.AbstractInsnNode;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.InsnList;
import org.objectweb.asm.tree.InsnNode;
import org.objectweb.asm.tree.LdcInsnNode;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;
import org.objectweb.asm.tree.TypeInsnNode;
import org.objectweb.asm.tree.VarInsnNode;

/**
 * [Copy] and [To a friend] after the screenshot line ({@code ShotHooks}) on Forge 1.7.10: the
 * chat's {@code printChatMessage} passes its line through {@code ShotHooks.shot} first thing,
 * and in the chat screen (where 1.7.10 takes a click) each click-event getter's result goes
 * through {@code ShotHooks.clicked}. Each rewrite only adds calls, never a branch, so the stack map
 * frames stay valid; the game's objects go as {@code Object} and are cast back to the method's
 * own types. Methods are matched by their MCP name (development) or SRG name (a released
 * game). Each class marks its rewrite in its static initializer.
 */
public final class ShotTransformer implements IClassTransformer {
    private static final String HOOKS = "to/fenek/skins/game/ShotHooks";
    private static final String OBJECT = "Ljava/lang/Object;";
    private static final String CHAT = "net.minecraft.client.gui.GuiNewChat";
    /** Where a click on the chat is taken: the screen (1.8 on) or the chat screen (1.7.10). */
    static final String CLICKS = "net.minecraft.client.gui.GuiChat";
    private static final List<String> PRINT = Arrays.asList("printChatMessage", "func_146227_a");
    /**
     * The method every line ends in, with its number: the answer to a Tab press comes to it
     * directly, past {@code printChatMessage}.
     */
    private static final List<String> PRINT_NUMBERED = Arrays.asList("printChatMessageWithOptionalDeletion", "func_146234_a");
    private static final List<String> CLICK_EVENT = Arrays.asList("getClickEvent", "getChatClickEvent", "func_150235_h");

    @Override
    public byte[] transform(String name, String transformedName, byte[] basicClass) {
        if (basicClass == null || !(CHAT.equals(transformedName) || CLICKS.equals(transformedName))) {
            return basicClass;
        }
        ClassNode node = new ClassNode();
        new ClassReader(basicClass).accept(node, 0);
        boolean chat = CHAT.equals(transformedName);
        if (!(chat ? chat(node) : clicks(node))) {
            return basicClass;
        }
        mark(node, chat ? "chat" : "click");
        ClassWriter writer = new ClassWriter(0);
        node.accept(writer);
        return writer.toByteArray();
    }

    private static boolean chat(ClassNode node) {
        boolean shot = false;
        // Forge 1.8.9's ASM has no generic types: its node.methods is a raw List.
        for (Object member : node.methods) {
            MethodNode method = (MethodNode) member;
            Type[] args = Type.getArgumentTypes(method.desc);
            if (args.length == 0 || args[0].getSort() != Type.OBJECT || Type.getReturnType(method.desc) != Type.VOID_TYPE) {
                continue;
            }
            boolean numbered = PRINT_NUMBERED.contains(method.name) && args.length == 2 && args[1] == Type.INT_TYPE;
            if (!numbered && !(PRINT.contains(method.name) && args.length == 1)) {
                continue;
            }
            InsnList call = new InsnList();
            call.add(new VarInsnNode(Opcodes.ALOAD, 1));
            call.add(new VarInsnNode(Opcodes.ALOAD, 0));
            call.add(new MethodInsnNode(Opcodes.INVOKESTATIC, HOOKS, numbered ? "printed" : "shot", "(" + OBJECT + OBJECT + ")" + OBJECT, false));
            call.add(new TypeInsnNode(Opcodes.CHECKCAST, args[0].getInternalName()));
            call.add(new VarInsnNode(Opcodes.ASTORE, 1));
            method.instructions.insert(call);
            method.maxStack = Math.max(method.maxStack, 2);
            shot |= !numbered;
        }
        return shot;
    }

    private static boolean clicks(ClassNode node) {
        int sites = 0;
        for (Object member : node.methods) {
            MethodNode method = (MethodNode) member;
            if ((method.access & Opcodes.ACC_STATIC) != 0) {
                continue;
            }
            boolean here = false;
            for (AbstractInsnNode insn : method.instructions.toArray()) {
                if (insn.getOpcode() != Opcodes.INVOKEVIRTUAL) {
                    continue;
                }
                MethodInsnNode get = (MethodInsnNode) insn;
                Type result = Type.getReturnType(get.desc);
                if (!CLICK_EVENT.contains(get.name) || !get.desc.startsWith("()") || result.getSort() != Type.OBJECT
                        || !result.getInternalName().endsWith("/ClickEvent")) {
                    continue;
                }
                InsnList call = new InsnList();
                call.add(new VarInsnNode(Opcodes.ALOAD, 0));
                call.add(new MethodInsnNode(Opcodes.INVOKESTATIC, HOOKS, "clicked", "(" + OBJECT + OBJECT + ")" + OBJECT,
                        false));
                call.add(new TypeInsnNode(Opcodes.CHECKCAST, result.getInternalName()));
                method.instructions.insert(insn, call);
                here = true;
                sites++;
            }
            if (here) {
                method.maxStack += 1;
            }
        }
        return sites > 0;
    }

    /** {@code ShotHooks.hook(kind)} first thing in the class's static initializer, made if it has none. */
    private static void mark(ClassNode node, String kind) {
        MethodNode init = null;
        for (Object member : node.methods) {
            if (((MethodNode) member).name.equals("<clinit>")) {
                init = (MethodNode) member;
            }
        }
        if (init == null) {
            init = new MethodNode(Opcodes.ACC_STATIC, "<clinit>", "()V", null, null);
            init.instructions.add(new InsnNode(Opcodes.RETURN));
            node.methods.add(init);
        }
        InsnList call = new InsnList();
        call.add(new LdcInsnNode(kind));
        call.add(new MethodInsnNode(Opcodes.INVOKESTATIC, HOOKS, "hook", "(Ljava/lang/String;)V", false));
        init.instructions.insert(call);
        init.maxStack = Math.max(init.maxStack, 1);
    }
}
