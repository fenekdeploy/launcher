package to.fenek.skins.agent;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.lang.classfile.ClassFile;
import java.lang.classfile.MethodModel;
import java.lang.classfile.Opcode;
import java.lang.classfile.instruction.InvokeInstruction;
import java.lang.constant.ClassDesc;
import java.lang.constant.MethodTypeDesc;
import java.util.ArrayList;
import java.util.List;
import org.junit.jupiter.api.Test;

class GuardAgentTest {
    private static final String CONSUMER = "java/util/function/Consumer";
    private static final String HOOK = "to/fenek/skins/game/GuardSwaps";
    private static final String TICK = "(L" + CONSUMER + ";Lc;)V";
    private static final String ENTITY = "(L" + CONSUMER + ";Ljava/lang/Object;La;)V";
    private static final MethodTypeDesc ACCEPT = MethodTypeDesc.ofDescriptor("(Ljava/lang/Object;)V");

    /** A level "a" whose "b" ticks an entity through a consumer, with a branch for the stack maps. */
    private static byte[] level(boolean calls, String... interfaces) {
        return ClassFile.of().build(ClassDesc.ofInternalName("a"), cls -> {
            cls.withInterfaceSymbols(java.util.Arrays.stream(interfaces).map(ClassDesc::ofInternalName).toList());
            cls.withMethodBody("b", MethodTypeDesc.ofDescriptor(TICK), ClassFile.ACC_PUBLIC, code -> {
                if (calls) {
                    var end = code.newLabel();
                    code.aload(2).ifnull(end).aload(1).aload(2)
                            .invokeinterface(ClassDesc.ofInternalName(CONSUMER), "accept", ACCEPT).labelBinding(end);
                }
                code.return_();
            });
        });
    }

    /** A stand-in for GuardTargets.targets with one three. */
    private static MethodModel targets(boolean itf, String hookDesc, boolean whole) {
        byte[] bytes = ClassFile.of().build(ClassDesc.ofInternalName("t"), cls -> cls.withMethodBody("targets",
                MethodTypeDesc.ofDescriptor("()V"), ClassFile.ACC_STATIC, code -> {
                    code.aconst_null().aconst_null().aconst_null();
                    if (itf) {
                        code.invokeinterface(ClassDesc.ofInternalName("i"), "b", MethodTypeDesc.ofDescriptor(TICK));
                    } else {
                        code.invokevirtual(ClassDesc.ofInternalName("a"), "b", MethodTypeDesc.ofDescriptor(TICK));
                    }
                    code.aconst_null().aconst_null()
                            .invokeinterface(ClassDesc.ofInternalName(CONSUMER), "accept", ACCEPT);
                    if (whole) {
                        code.aconst_null().aconst_null().aconst_null()
                                .invokestatic(ClassDesc.ofInternalName(HOOK), "entity", MethodTypeDesc.ofDescriptor(hookDesc));
                    }
                    code.return_();
                }));
        return ClassFile.of().parse(bytes).methods().getFirst();
    }

    private static List<InvokeInstruction> calls(byte[] bytes) {
        List<InvokeInstruction> calls = new ArrayList<>();
        for (MethodModel method : ClassFile.of().parse(bytes).methods()) {
            method.code().ifPresent(code -> code.forEach(e -> {
                if (e instanceof InvokeInstruction call) {
                    calls.add(call);
                }
            }));
        }
        return calls;
    }

    @Test
    void theTickCallBecomesTheHookWithTheObject() {
        List<GuardAgent.Swap> swaps = GuardAgent.read(targets(false, ENTITY, true));
        assertEquals(1, swaps.size());
        byte[] swapped = GuardAgent.swap(level(true), swaps, null);
        assertNotNull(swapped);
        List<InvokeInstruction> calls = calls(swapped);
        assertEquals(1, calls.size());
        assertEquals(Opcode.INVOKESTATIC, calls.get(0).opcode());
        assertEquals(HOOK, calls.get(0).owner().asInternalName());
        assertEquals(ENTITY, calls.get(0).typeSymbol().descriptorString());
        // The class still verifies, its stack maps made again.
        ClassFile.of().verify(swapped).forEach(error -> {
            throw error;
        });
    }

    @Test
    void aHookThatDoesNotFitMeansNoGuard() {
        // The hook must take the consumer, the entity and the level, in that order, and give nothing back.
        assertTrue(GuardAgent.read(targets(false, "(L" + CONSUMER + ";Ljava/lang/Object;)V", true)).isEmpty());
        assertTrue(GuardAgent.read(targets(false, "(Ljava/lang/Object;L" + CONSUMER + ";La;)V", true)).isEmpty());
        assertTrue(GuardAgent.read(targets(false, "(L" + CONSUMER + ";Ljava/lang/Object;La;)I", true)).isEmpty());
        assertTrue(GuardAgent.read(targets(false, ENTITY, false)).isEmpty());
    }

    @Test
    void aClassWithoutTheCallIsLeftAsItIs() {
        List<GuardAgent.Swap> swaps = GuardAgent.read(targets(false, ENTITY, true));
        assertNull(GuardAgent.swap(level(false), swaps, null));
    }

    @Test
    void anInterfacesMethodIsSwappedInEachClassNamingItThatHasTheCall() {
        List<GuardAgent.Swap> swaps = GuardAgent.read(targets(true, ENTITY, true));
        assertEquals(1, swaps.size());
        assertTrue(swaps.get(0).anyImplementor());
        GuardAgent.Transformer transformer = new GuardAgent.Transformer(swaps);
        assertNotNull(transformer.transform(null, "z", null, null, level(true, "i")));
        // One without the call, or not naming the interface, is not changed.
        assertNull(transformer.transform(null, "z", null, null, level(false, "i")));
        assertNull(transformer.transform(null, "z", null, null, level(true)));
    }

    @Test
    void thisJarsTargetsAreTheThreeTicks() {
        List<GuardAgent.Swap> swaps = GuardAgent.swaps();
        assertEquals(3, swaps.size());
        assertEquals("net/minecraft/world/level/Level", swaps.get(0).in().owner());
        assertTrue(swaps.get(1).anyImplementor());
        assertEquals("net/minecraft/world/entity/player/Inventory", swaps.get(2).in().owner());
    }

    @Test
    void noGuardWithoutTheFlag() {
        assertFalse(System.getProperties().containsKey(GuardAgent.PROPERTY));
    }
}
