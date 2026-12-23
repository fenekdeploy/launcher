package to.fenek.skins.agent;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

import java.lang.classfile.ClassFile;
import java.lang.classfile.CodeElement;
import java.lang.classfile.MethodModel;
import java.lang.classfile.instruction.InvokeInstruction;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.util.List;
import org.junit.jupiter.api.Test;

class AgentTest {
    private static final ClassDesc INFO = ClassDesc.ofInternalName(Agent.TARGET);
    private static final ClassDesc SKIN = ClassDesc.of("net.minecraft.world.entity.player.PlayerSkin");

    /** A stand-in PlayerInfo whose getSkin() returns from two places. */
    private static byte[] playerInfo() {
        return ClassFile.of().build(INFO, cls -> cls
                .withMethodBody("getSkin", MethodTypeDesc.of(SKIN), ClassFile.ACC_PUBLIC, code -> {
                    var other = code.newLabel();
                    code.iconst_0().ifeq(other).aconst_null().areturn().labelBinding(other).aconst_null().areturn();
                })
                .withMethodBody("getSkinLater", MethodTypeDesc.of(SKIN), ClassFile.ACC_PUBLIC,
                        code -> code.aconst_null().areturn()));
    }

    private static List<String> calls(byte[] bytes, String method) {
        MethodModel model = ClassFile.of().parse(bytes).methods().stream()
                .filter(m -> m.methodName().equalsString(method)).findFirst().orElseThrow();
        return model.code().orElseThrow().elementStream()
                .filter(e -> e instanceof InvokeInstruction)
                .map(e -> ((InvokeInstruction) e).owner().asInternalName() + "." + ((InvokeInstruction) e).name())
                .toList();
    }

    @Test
    void everyReturnOfGetSkinPassesThroughTheHook() {
        byte[] hooked = Agent.hook(playerInfo());
        String hook = AgentHooks.class.getName().replace('.', '/') + ".skin";
        assertEquals(List.of(hook, hook), calls(hooked, "getSkin"));
        assertEquals(List.of(), calls(hooked, "getSkinLater"));
        // The rewritten class still verifies as a class file.
        ClassFile.of().verify(hooked).forEach(error -> { throw error; });
    }

    private static final ClassDesc SERVER = ClassDesc.ofInternalName("net/minecraft/server/MinecraftServer");
    private static final ClassDesc NAME = ClassDesc.of("net.minecraft.server.players.NameAndId");
    private static final ClassDesc RIGHTS = ClassDesc.of("net.minecraft.server.permissions.LevelBasedPermissionSet");
    private static final String HOOKS = AgentHooks.class.getName().replace('.', '/');

    @Test
    void theLoginAsksTheDoorAfterEachMojangCheck() {
        byte[] login = ClassFile.of().build(ClassDesc.ofInternalName(Agent.LOGIN), cls -> cls
                .withMethodBody("handleHello", MethodTypeDesc.ofDescriptor("()V"), ClassFile.ACC_PUBLIC, code -> code
                        .aconst_null().invokevirtual(SERVER, "usesAuthentication", MethodTypeDesc.ofDescriptor("()Z"))
                        .pop().return_()));
        byte[] hooked = Agent.auth(login);
        assertEquals(List.of("net/minecraft/server/MinecraftServer.usesAuthentication", HOOKS + ".auth"),
                calls(hooked, "handleHello"));
        ClassFile.of().verify(hooked).forEach(error -> { throw error; });
        // No such call: the class is left alone.
        assertNull(Agent.auth(ClassFile.of().build(ClassDesc.ofInternalName(Agent.LOGIN), cls -> { })));
    }

    @Test
    void theServerAndThePlayerListPassThroughTheDoor() {
        byte[] integrated = ClassFile.of().build(ClassDesc.ofInternalName(Agent.INTEGRATED), cls -> cls
                .withMethodBody("isPublished", MethodTypeDesc.ofDescriptor("()Z"), ClassFile.ACC_PUBLIC,
                        code -> code.iconst_0().ireturn())
                .withMethodBody("getProfilePermissions", MethodTypeDesc.of(RIGHTS, NAME), ClassFile.ACC_PUBLIC,
                        code -> code.aconst_null().areturn()));
        byte[] hooked = Agent.integrated(integrated);
        assertEquals(List.of(HOOKS + ".published"), calls(hooked, "isPublished"));
        assertEquals(List.of(HOOKS + ".permissions"), calls(hooked, "getProfilePermissions"));
        ClassFile.of().verify(hooked).forEach(error -> { throw error; });
        // 26.1 and 26.2: no rights of its own, so only publishing passes through the door.
        byte[] older = Agent.integrated(ClassFile.of().build(ClassDesc.ofInternalName(Agent.INTEGRATED), cls -> cls
                .withMethodBody("isPublished", MethodTypeDesc.ofDescriptor("()Z"), ClassFile.ACC_PUBLIC,
                        code -> code.iconst_0().ireturn())));
        assertEquals(List.of(HOOKS + ".published"), calls(older, "isPublished"));
        ClassFile.of().verify(older).forEach(error -> { throw error; });
        // Rights of its own that cannot be hooked: the class is left alone.
        assertNull(Agent.integrated(ClassFile.of().build(ClassDesc.ofInternalName(Agent.INTEGRATED), cls -> cls
                .withMethodBody("isPublished", MethodTypeDesc.ofDescriptor("()Z"), ClassFile.ACC_PUBLIC,
                        code -> code.iconst_0().ireturn())
                .withMethodBody("getProfilePermissions", MethodTypeDesc.of(RIGHTS, NAME), ClassFile.ACC_PUBLIC,
                        code -> code.aconst_null().athrow()))));
        // Rights of its own under other types: no hook would keep the guest's rights, so left alone.
        assertNull(Agent.integrated(ClassFile.of().build(ClassDesc.ofInternalName(Agent.INTEGRATED), cls -> cls
                .withMethodBody("isPublished", MethodTypeDesc.ofDescriptor("()Z"), ClassFile.ACC_PUBLIC,
                        code -> code.iconst_0().ireturn())
                .withMethodBody("getProfilePermissions", MethodTypeDesc.of(ConstantDescs.CD_Object, NAME),
                        ClassFile.ACC_PUBLIC, code -> code.aconst_null().areturn()))));
        // Not publishing at all: left alone.
        assertNull(Agent.integrated(ClassFile.of().build(ClassDesc.ofInternalName(Agent.INTEGRATED), cls -> { })));

        byte[] players = ClassFile.of().build(ClassDesc.ofInternalName(Agent.PLAYERS), cls -> cls
                .withMethodBody("isOp", MethodTypeDesc.of(java.lang.constant.ConstantDescs.CD_boolean, NAME),
                        ClassFile.ACC_PUBLIC, code -> code.iconst_1().ireturn()));
        byte[] op = Agent.op(players);
        assertEquals(List.of(HOOKS + ".op"), calls(op, "isOp"));
        ClassFile.of().verify(op).forEach(error -> { throw error; });

        byte[] listener = ClassFile.of().build(ClassDesc.ofInternalName(Agent.LISTENER), cls -> cls
                .withMethodBody("startMemoryChannel", MethodTypeDesc.ofDescriptor("()Ljava/net/SocketAddress;"),
                        ClassFile.ACC_PUBLIC, code -> code.aconst_null().areturn()));
        byte[] local = Agent.local(listener);
        assertEquals(List.of(HOOKS + ".local"), calls(local, "startMemoryChannel"));
        ClassFile.of().verify(local).forEach(error -> { throw error; });
    }

    @Test
    void eachScreenTheGameSetsPassesThroughTheRestartHook() {
        ClassDesc screen = ClassDesc.of("net.minecraft.client.gui.screens.Screen");
        byte[] gui = ClassFile.of().build(ClassDesc.ofInternalName(Agent.GUI), cls -> cls
                .withMethodBody("setScreen", MethodTypeDesc.of(ClassDesc.ofDescriptor("V"), screen),
                        ClassFile.ACC_PUBLIC, code -> code.return_())
                .withMethodBody("screen", MethodTypeDesc.of(screen), ClassFile.ACC_PUBLIC,
                        code -> code.aconst_null().areturn()));
        byte[] hooked = Agent.screens(gui);
        assertEquals(List.of(HOOKS + ".restart"), calls(hooked, "setScreen"));
        assertEquals(List.of(), calls(hooked, "screen"));
        ClassFile.of().verify(hooked).forEach(error -> { throw error; });
        assertNull(Agent.screens(ClassFile.of().build(ClassDesc.ofInternalName(Agent.GUI), cls -> { })));
        // Up to 26.1.2 the game sets screens itself.
        byte[] game = Agent.screens(ClassFile.of().build(ClassDesc.ofInternalName(Agent.MINECRAFT), cls -> cls
                .withMethodBody("setScreen", MethodTypeDesc.of(ClassDesc.ofDescriptor("V"), screen),
                        ClassFile.ACC_PUBLIC, code -> code.return_())));
        assertEquals(List.of(HOOKS + ".restart"), calls(game, "setScreen"));
        ClassFile.of().verify(game).forEach(error -> { throw error; });
    }

    @Test
    void theGamesMenusEndInTheInviteHook() {
        for (String[] menu : new String[][] {{Agent.PAUSE, "pauseMenu"}, {Agent.LAN, "lanMenu"},
                {Agent.LAN_OPTIONS, "lanMenu"}, {Agent.WORLD_OPTIONS, "lanMenu"}}) {
            byte[] screen = ClassFile.of().build(ClassDesc.ofInternalName(menu[0]), cls -> cls
                    .withSuperclass(ClassDesc.of("net.minecraft.client.gui.screens.Screen"))
                    .withMethodBody("init", MethodTypeDesc.ofDescriptor("()V"), ClassFile.ACC_PROTECTED,
                            code -> code.return_())
                    .withMethodBody("init", MethodTypeDesc.ofDescriptor("(II)V"), ClassFile.ACC_PUBLIC,
                            code -> code.return_()));
            assertEquals(List.of(HOOKS + "." + menu[1]), calls(Agent.menu(screen, menu[1]), "init"));
        }
        assertNull(Agent.menu(ClassFile.of().build(ClassDesc.ofInternalName(Agent.PAUSE), cls -> { }), "pauseMenu"));
    }

    @Test
    void everyPlayerRendererGetsTheDecorAndGlowLayers() {
        ClassDesc avatar = ClassDesc.ofInternalName(Agent.AVATAR);
        byte[] renderer = ClassFile.of().build(avatar, cls -> cls
                .withMethodBody("<init>", MethodTypeDesc.ofDescriptor("()V"), ClassFile.ACC_PUBLIC,
                        code -> code.aload(0).invokespecial(ClassDesc.of("java.lang.Object"), "<init>",
                                MethodTypeDesc.ofDescriptor("()V")).return_()));
        byte[] hooked = Agent.glowLayer(renderer);
        assertEquals(List.of("java/lang/Object.<init>", HOOKS + ".decorLayer", Agent.AVATAR + ".addLayer",
                HOOKS + ".glowLayer", Agent.AVATAR + ".addLayer"), calls(hooked, "<init>"));
        ClassFile.of().verify(hooked).forEach(error -> { throw error; });
    }

    @Test
    void theCapeIsDrawnThroughTheGlowHook() {
        ClassDesc collector = ClassDesc.ofInternalName("net/minecraft/client/renderer/SubmitNodeCollector");
        byte[] cape = ClassFile.of().build(ClassDesc.ofInternalName(Agent.CAPE), cls -> cls
                .withMethodBody("submit", MethodTypeDesc.ofDescriptor("(L" + "net/minecraft/client/renderer/SubmitNodeCollector;)V"),
                        ClassFile.ACC_PUBLIC, code -> code.aload(1).aconst_null().aconst_null().aconst_null().aconst_null()
                                .iconst_0().iconst_0().iconst_0()
                                .invokeinterface(collector, "submitModel", MethodTypeDesc.ofDescriptor(Agent.SUBMIT_MODEL))
                                .return_()));
        byte[] hooked = Agent.glowCape(cape);
        assertEquals(List.of(HOOKS + ".cape"), calls(hooked, "submit"));
        ClassFile.of().verify(hooked).forEach(error -> { throw error; });
        // 26.1 and 26.2 draw it with a crumbling overlay after it.
        byte[] older = ClassFile.of().build(ClassDesc.ofInternalName(Agent.CAPE), cls -> cls
                .withMethodBody("submit", MethodTypeDesc.ofDescriptor("(L" + "net/minecraft/client/renderer/SubmitNodeCollector;)V"),
                        ClassFile.ACC_PUBLIC, code -> code.aload(1).aconst_null().aconst_null().aconst_null().aconst_null()
                                .iconst_0().iconst_0().iconst_0().aconst_null()
                                .invokeinterface(collector, "submitModel",
                                        MethodTypeDesc.ofDescriptor(Agent.SUBMIT_MODEL_CRUMBLING))
                                .return_()));
        byte[] hookedOlder = Agent.glowCape(older);
        assertEquals(List.of(HOOKS + ".capeWithCrumbling"), calls(hookedOlder, "submit"));
        ClassFile.of().verify(hookedOlder).forEach(error -> { throw error; });
        // A cape layer drawn some other way is left as it is.
        assertNull(Agent.glowCape(ClassFile.of().build(ClassDesc.ofInternalName(Agent.CAPE), cls -> { })));
    }

    @Test
    void junkIsRefused() {
        assertThrows(IllegalArgumentException.class, () -> Agent.hook(new byte[] {1, 2, 3}));
    }

    private static List<Object> constants(byte[] bytes) {
        return ClassFile.of().parse(bytes).methods().stream()
                .filter(m -> m.methodName().equalsString("<clinit>"))
                .flatMap(m -> m.code().orElseThrow().elementStream())
                .filter(e -> e instanceof java.lang.classfile.instruction.ConstantInstruction)
                .map(e -> (Object) ((java.lang.classfile.instruction.ConstantInstruction) e).constantValue())
                .toList();
    }

    @Test
    void theWorldHasTimeToSaveWhileTheGameCloses() {
        ClassDesc duration = ClassDesc.of("java.time.Duration");
        ClassDesc self = ClassDesc.ofInternalName(Agent.WATCHDOG);
        byte[] watchdog = ClassFile.of().build(self, cls -> cls
                .withField("CRASH_REPORT_PRELOAD_LOAD", duration, ClassFile.ACC_STATIC | ClassFile.ACC_FINAL)
                .withMethodBody("<clinit>", MethodTypeDesc.of(ConstantDescs.CD_void), ClassFile.ACC_STATIC, code -> code
                        .loadConstant(15L)
                        .invokestatic(duration, "ofSeconds", MethodTypeDesc.of(duration, ConstantDescs.CD_long))
                        .putstatic(self, "CRASH_REPORT_PRELOAD_LOAD", duration)
                        .return_()));
        assertEquals(List.of(120L), constants(Agent.closing(watchdog)));
        // A release that waits another time is left as it is.
        byte[] other = ClassFile.of().build(self, cls -> cls
                .withMethodBody("<clinit>", MethodTypeDesc.of(ConstantDescs.CD_void), ClassFile.ACC_STATIC, code -> code
                        .loadConstant(30L).pop2().return_()));
        assertNull(Agent.closing(other));
    }
}
