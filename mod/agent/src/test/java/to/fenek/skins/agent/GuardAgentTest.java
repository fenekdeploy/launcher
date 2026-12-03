package to.fenek.skins.agent;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import org.junit.jupiter.api.Test;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.tree.AbstractInsnNode;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.InsnList;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;
import org.objectweb.asm.tree.VarInsnNode;

class GuardAgentTest {
    private static final String CONSUMER = "java/util/function/Consumer";
    private static final String HOOK = "to/fenek/skins/game/GuardSwaps";

    /** As the obfuscated game has it: a level "a" whose "b" ticks an entity through a consumer. */
    private static byte[] level(boolean calls, String... interfaces) {
        ClassWriter writer = new ClassWriter(ClassWriter.COMPUTE_FRAMES | ClassWriter.COMPUTE_MAXS) {
            @Override
            protected String getCommonSuperClass(String a, String b) {
                return "java/lang/Object";
            }
        };
        writer.visit(Opcodes.V1_8, Opcodes.ACC_PUBLIC, "a", null, "java/lang/Object", interfaces);
        MethodVisitor m = writer.visitMethod(Opcodes.ACC_PUBLIC, "b", "(L" + CONSUMER + ";Lc;)V", null, null);
        m.visitCode();
        if (calls) {
            m.visitVarInsn(Opcodes.ALOAD, 1);
            m.visitVarInsn(Opcodes.ALOAD, 2);
            m.visitMethodInsn(Opcodes.INVOKEINTERFACE, CONSUMER, "accept", "(Ljava/lang/Object;)V", true);
        }
        m.visitInsn(Opcodes.RETURN);
        m.visitMaxs(0, 0);
        m.visitEnd();
        writer.visitEnd();
        return writer.toByteArray();
    }

    private static MethodNode targets(boolean itf, String hookDesc) {
        MethodNode method = new MethodNode(Opcodes.ACC_STATIC, "targets", "()V", null, null);
        InsnList insns = method.instructions;
        insns.add(new MethodInsnNode(itf ? Opcodes.INVOKEINTERFACE : Opcodes.INVOKEVIRTUAL, itf ? "i" : "a", "b",
                "(L" + CONSUMER + ";Lc;)V", itf));
        insns.add(new MethodInsnNode(Opcodes.INVOKEINTERFACE, CONSUMER, "accept", "(Ljava/lang/Object;)V", true));
        insns.add(new MethodInsnNode(Opcodes.INVOKESTATIC, HOOK, "entity", hookDesc, false));
        return method;
    }

    private static final String ENTITY = "(L" + CONSUMER + ";Ljava/lang/Object;La;)V";

    private static List<MethodInsnNode> calls(byte[] bytes) {
        ClassNode node = new ClassNode();
        new ClassReader(bytes).accept(node, 0);
        List<MethodInsnNode> calls = new ArrayList<>();
        for (MethodNode method : node.methods) {
            for (AbstractInsnNode insn : method.instructions.toArray()) {
                if (insn instanceof MethodInsnNode) {
                    calls.add((MethodInsnNode) insn);
                }
            }
        }
        return calls;
    }

    @Test
    void theTickCallBecomesTheHookWithTheObject() {
        List<GuardAgent.Swap> swaps = GuardAgent.read(targets(false, ENTITY));
        assertEquals(1, swaps.size());
        byte[] swapped = GuardAgent.swap(level(true), swaps);
        assertNotNull(swapped);
        List<MethodInsnNode> calls = calls(swapped);
        assertEquals(1, calls.size());
        assertEquals(HOOK, calls.get(0).owner);
        assertEquals(ENTITY, calls.get(0).desc);
        assertEquals(Opcodes.ALOAD, calls.get(0).getPrevious().getOpcode());
    }

    @Test
    void aHookThatDoesNotFitMeansNoGuard() {
        // The hook must take the consumer, the entity and the level, in that order.
        assertTrue(GuardAgent.read(targets(false, "(L" + CONSUMER + ";Ljava/lang/Object;)V")).isEmpty());
        assertTrue(GuardAgent.read(targets(false, "(Ljava/lang/Object;L" + CONSUMER + ";La;)V")).isEmpty());
        assertTrue(GuardAgent.read(targets(false, "(L" + CONSUMER + ";Ljava/lang/Object;La;)I")).isEmpty());
        MethodNode short2 = targets(false, ENTITY);
        short2.instructions.remove(short2.instructions.getLast());
        assertTrue(GuardAgent.read(short2).isEmpty());
    }

    @Test
    void aClassWithoutTheCallIsLeftAsItIs() {
        List<GuardAgent.Swap> swaps = GuardAgent.read(targets(false, ENTITY));
        assertNull(GuardAgent.swap(level(false), swaps));
    }

    @Test
    void anInterfacesMethodIsSwappedInEachClassNamingItThatHasTheCall() {
        List<GuardAgent.Swap> swaps = GuardAgent.read(targets(true, ENTITY));
        assertEquals(1, swaps.size());
        assertTrue(swaps.get(0).anyImplementor());
        GuardAgent.Transformer transformer = new GuardAgent.Transformer(swaps);
        assertNotNull(transformer.transform(null, "z", null, null, level(true, "i")));
        // One without the call, or not naming the interface, is not changed.
        assertNull(transformer.transform(null, "z", null, null, level(false, "i")));
        assertNull(transformer.transform(null, "z", null, null, level(true)));
    }

    @Test
    void aHookMayAlsoTakeTheMethodsOwnArguments() {
        // What the glow draws with: all of them after the object, or none.
        String withArgs = "(L" + CONSUMER + ";Ljava/lang/Object;La;L" + CONSUMER + ";Lc;)V";
        List<GuardAgent.Swap> swaps = GuardAgent.read(targets(false, withArgs));
        assertEquals(1, swaps.size());
        assertTrue(swaps.get(0).withArgs());
        ClassNode node = new ClassNode();
        new ClassReader(GuardAgent.swap(level(true), swaps)).accept(node, 0);
        List<Integer> loads = new ArrayList<>();
        for (AbstractInsnNode insn : node.methods.get(0).instructions.toArray()) {
            if (insn.getOpcode() == Opcodes.ALOAD) {
                loads.add(((VarInsnNode) insn).var);
            }
        }
        // The call's object and argument, then the object and the method's two arguments.
        assertEquals(Arrays.asList(1, 2, 0, 1, 2), loads);
        assertTrue(GuardAgent.read(targets(false, "(L" + CONSUMER + ";Ljava/lang/Object;La;L" + CONSUMER + ";)V"))
                .isEmpty());
        assertTrue(GuardAgent.read(targets(false, "(L" + CONSUMER + ";Ljava/lang/Object;La;Lc;L" + CONSUMER + ";)V"))
                .isEmpty());
    }

    @Test
    void aReleaseWithTheGlowHasItsTwoSwaps() {
        // The cape's draw and a living thing's, where this release's jar has them at all.
        boolean has = GuardAgent.class.getClassLoader().getResource(GuardAgent.GLOW + ".class") != null;
        assertEquals(has ? 2 : 0, GuardAgent.swaps(GuardAgent.GLOW).size());
    }

    @Test
    void aNestedClassNamesWhatOnlyItsKindCan() {
        List<GuardAgent.Swap> swaps = GuardAgent.swaps("to/fenek/skins/agent/NestedTargets");
        assertEquals(1, swaps.size());
        assertEquals("java/util/ArrayList", swaps.get(0).in.owner);
        assertEquals("clear", swaps.get(0).in.name);
    }

    @Test
    void noTargetsWithoutTheFlag() {
        assertFalse(System.getProperties().containsKey(GuardAgent.PROPERTY));
        assertEquals(Collections.emptyList(), GuardAgent.read(new MethodNode(Opcodes.ACC_STATIC, "targets", "()V",
                null, null)));
    }
}
