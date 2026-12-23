package to.fenek.skins.coremod;

import java.util.Arrays;
import java.util.List;
import net.minecraft.launchwrapper.IClassTransformer;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.tree.AbstractInsnNode;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.InsnList;
import org.objectweb.asm.tree.InsnNode;
import org.objectweb.asm.tree.LdcInsnNode;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;
import org.objectweb.asm.tree.VarInsnNode;

/**
 * The invite door, "Open to LAN" without an account and "Invite friends" in
 * the menus on Forge 1.7.10 to 1.12.2, which have no Mixin: what the Mixins of the
 * newer versions hook, rewritten in here as calls of {@code DoorHooks}. Each rewrite only adds
 * calls before a return or after a call, never a branch, so the stack map frames stay valid; a
 * class of any other shape is left as it is. Methods are matched by their MCP name
 * (development) or SRG name (a released game). A class whose rewrite the door needs marks it in
 * its static initializer, and the door opens only with all of them marked.
 */
public final class InviteTransformer implements IClassTransformer {
    private static final String DOOR = "to/fenek/skins/game/DoorHooks";
    private static final String INVITE = "to/fenek/skins/invite/Invite";
    private static final String OBJECT = "Ljava/lang/Object;";
    private static final String PROFILE = "Lcom/mojang/authlib/GameProfile;";
    private static final String ADDRESS = "Ljava/net/SocketAddress;";
    private static final List<String> LOCAL = Arrays.asList("addLocalEndpoint", "func_151270_a");
    private static final List<String> STOP = Arrays.asList("terminateEndpoints", "func_151268_b");
    private static final List<String> START = Arrays.asList("processLoginStart", "func_147316_a");
    private static final List<String> ONLINE = Arrays.asList("isServerInOnlineMode", "func_71266_T");
    private static final List<String> PUBLIC = Arrays.asList("getPublic", "func_71344_c");
    private static final List<String> COMMANDS = Arrays.asList("canSendCommands", "func_152596_g");
    private static final List<String> LAYOUT = Arrays.asList("initGui", "func_73866_w_");

    @Override
    public byte[] transform(String name, String transformedName, byte[] basicClass) {
        if (basicClass == null || transformedName == null) {
            return basicClass;
        }
        switch (transformedName) {
            case "net.minecraft.network.NetworkSystem": {
                ClassNode node = read(basicClass);
                beforeReturns(node, LOCAL, "()" + ADDRESS, Opcodes.ARETURN, 1, DOOR, "local", "(" + ADDRESS + OBJECT + ")" + ADDRESS);
                if (beforeReturns(node, STOP, "()V", Opcodes.RETURN, 1, DOOR, "stopping", "(" + OBJECT + ")V")) {
                    mark(node, "stopping");
                }
                return write(node);
            }
            case "net.minecraft.server.network.NetHandlerLoginServer": {
                ClassNode node = read(basicClass);
                if (!auth(node)) {
                    return basicClass;
                }
                mark(node, "auth");
                return write(node);
            }
            case "net.minecraft.server.integrated.IntegratedServer": {
                ClassNode node = read(basicClass);
                if (beforeReturns(node, PUBLIC, "()Z", Opcodes.IRETURN, 1, DOOR, "published", "(Z" + OBJECT + ")Z")) {
                    mark(node, "published");
                }
                return write(node);
            }
            // The player list, by its name in 1.7.10 and 1.8.9 and from 1.9 on.
            case "net.minecraft.server.management.ServerConfigurationManager":
            case "net.minecraft.server.management.PlayerList": {
                ClassNode node = read(basicClass);
                if (!beforeReturns(node, COMMANDS, "(" + PROFILE + ")Z", Opcodes.IRETURN, 2, DOOR, "op",
                        "(Z" + OBJECT + PROFILE + ")Z")) {
                    return basicClass;
                }
                mark(node, "op");
                return write(node);
            }
            case "net.minecraft.client.gui.GuiIngameMenu":
                return menu(basicClass, "pauseMenu");
            case "net.minecraft.client.gui.GuiShareToLan":
                return menu(basicClass, "lanMenu");
            default:
                return basicClass;
        }
    }

    private static byte[] menu(byte[] basicClass, String hook) {
        ClassNode node = read(basicClass);
        return beforeReturns(node, LAYOUT, "()V", Opcodes.RETURN, 1, DOOR, hook, "(" + OBJECT + ")V") ? write(node) : basicClass;
    }

    static ClassNode read(byte[] basicClass) {
        ClassNode node = new ClassNode();
        new ClassReader(basicClass).accept(node, 0);
        return node;
    }

    static byte[] write(ClassNode node) {
        ClassWriter writer = new ClassWriter(0);
        node.accept(writer);
        return writer.toByteArray();
    }

    /**
     * Before every return of the method: the object (and its argument, with {@code loads} 2),
     * then the hook, which takes the value returned and gives back the one to return. Whether
     * there was one.
     */
    static boolean beforeReturns(ClassNode node, List<String> names, String desc, int opcode, int loads,
            String hooks, String hook, String hookDesc) {
        boolean found = false;
        // Forge 1.8.9's ASM has no generic types: its node.methods is a raw List.
        for (Object member : node.methods) {
            MethodNode method = (MethodNode) member;
            if (!names.contains(method.name) || !method.desc.equals(desc)) {
                continue;
            }
            for (AbstractInsnNode insn : method.instructions.toArray()) {
                if (insn.getOpcode() == opcode) {
                    InsnList call = new InsnList();
                    for (int slot = 0; slot < loads; slot++) {
                        call.add(new VarInsnNode(Opcodes.ALOAD, slot));
                    }
                    call.add(new MethodInsnNode(Opcodes.INVOKESTATIC, hooks, hook, hookDesc, false));
                    method.instructions.insertBefore(insn, call);
                    found = true;
                }
            }
            method.maxStack += loads;
        }
        return found;
    }

    /** The login handler's one {@code isServerInOnlineMode()} goes through {@code DoorHooks.auth}. */
    private static boolean auth(ClassNode node) {
        MethodNode start = null;
        AbstractInsnNode online = null;
        int sites = 0;
        for (Object member : node.methods) {
            MethodNode method = (MethodNode) member;
            if (!START.contains(method.name)) {
                continue;
            }
            for (AbstractInsnNode insn : method.instructions.toArray()) {
                if (insn.getOpcode() == Opcodes.INVOKEVIRTUAL && ONLINE.contains(((MethodInsnNode) insn).name)
                        && ((MethodInsnNode) insn).desc.equals("()Z")) {
                    start = method;
                    online = insn;
                    sites++;
                }
            }
        }
        if (sites != 1) {
            return false;
        }
        InsnList call = new InsnList();
        call.add(new VarInsnNode(Opcodes.ALOAD, 0));
        call.add(new MethodInsnNode(Opcodes.INVOKESTATIC, DOOR, "auth", "(Z" + OBJECT + ")Z", false));
        start.instructions.insert(online, call);
        start.maxStack += 1;
        return true;
    }

    /** {@code Invite.hook(kind)} first thing in the class's static initializer, made if it has none. */
    static void mark(ClassNode node, String kind) {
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
        call.add(new MethodInsnNode(Opcodes.INVOKESTATIC, INVITE, "hook", "(Ljava/lang/String;)V", false));
        init.instructions.insert(call);
        init.maxStack = Math.max(init.maxStack, 1);
    }
}
