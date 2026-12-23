package to.fenek.skins.agent;

import to.fenek.skins.invite.Invite;
import to.fenek.skins.shot.Shots;
import to.fenek.skins.core.Closing;
import java.io.IOException;
import java.io.InputStream;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.CodeElement;
import java.lang.classfile.CodeTransform;
import java.lang.classfile.MethodModel;
import java.lang.classfile.Opcode;
import java.lang.classfile.instruction.ConstantInstruction;
import java.lang.classfile.instruction.InvokeInstruction;
import java.lang.classfile.instruction.ReturnInstruction;
import java.lang.constant.ClassDesc;
import java.lang.constant.MethodTypeDesc;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.net.URL;
import java.security.ProtectionDomain;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.BiConsumer;
import java.util.function.Predicate;

/**
 * Fenek Skins for Minecraft 26.3 without a mod loader. The launcher adds
 * {@code -javaagent:} to the game's command line; this rewrites
 * {@code PlayerInfo.getSkin()} so every value it returns passes through
 * {@link AgentHooks#skin}, as the loaders' Mixin does, and the few server methods the
 * invite door needs. The game's class names are not obfuscated from 26.1, so
 * nothing needs mapping.
 */
public final class Agent {
    static final String TARGET = "net/minecraft/client/multiplayer/PlayerInfo";
    static final String LISTENER = "net/minecraft/server/network/ServerConnectionListener";
    static final String LOGIN = "net/minecraft/server/network/ServerLoginPacketListenerImpl";
    static final String INTEGRATED = "net/minecraft/client/server/IntegratedServer";
    static final String PLAYERS = "net/minecraft/server/players/PlayerList";
    static final String CHAT = "net/minecraft/client/gui/components/ChatComponent";
    static final String CHAT_SCREEN = "net/minecraft/client/gui/screens/ChatScreen";
    static final String GUI = "net/minecraft/client/gui/Gui";
    static final String WATCHDOG = "com/mojang/blaze3d/platform/ClientShutdownWatchdog";
    static final String MINECRAFT = "net/minecraft/client/Minecraft";
    static final String AVATAR = "net/minecraft/client/renderer/entity/player/AvatarRenderer";
    static final String CAPE = "net/minecraft/client/renderer/entity/layers/CapeLayer";
    static final String PAUSE = "net/minecraft/client/gui/screens/PauseScreen";
    /** The screen that opens a world to LAN: 26.1's, 26.2's and the one from 26.3 on. */
    static final String LAN = "net/minecraft/client/gui/screens/ShareToLanScreen";
    static final String LAN_OPTIONS = "net/minecraft/client/gui/screens/MultiplayerOptionsScreen";
    static final String WORLD_OPTIONS = "net/minecraft/client/gui/screens/WorldOptionsScreen";
    private static final String LAYER = "Lnet/minecraft/client/renderer/entity/layers/RenderLayer;";
    private static final String COLLECTOR = "net/minecraft/client/renderer/SubmitNodeCollector";
    /** What a cape is drawn with: model, state, pose, render type, light, overlay, outline. */
    static final String SUBMIT_MODEL = "(Lnet/minecraft/client/model/Model;Ljava/lang/Object;"
            + "Lcom/mojang/blaze3d/vertex/PoseStack;Lnet/minecraft/client/renderer/rendertype/RenderType;III)V";
    /** The same in 26.1 and 26.2, with a crumbling overlay after it. */
    static final String SUBMIT_MODEL_CRUMBLING = SUBMIT_MODEL.substring(0, SUBMIT_MODEL.length() - 2)
            + "Lnet/minecraft/client/renderer/feature/ModelFeatureRenderer$CrumblingOverlay;)V";
    private static final String SCREEN = "Lnet/minecraft/client/gui/screens/Screen;";
    private static final String STYLE = "net/minecraft/network/chat/Style";
    private static final String COMPONENT = "Lnet/minecraft/network/chat/Component;";
    private static final String CLICK = "Lnet/minecraft/network/chat/ClickEvent;";
    private static final String SERVER = "net/minecraft/server/MinecraftServer";
    private static final String SKIN = "Lnet/minecraft/world/entity/player/PlayerSkin;";
    private static final String NAME = "Lnet/minecraft/server/players/NameAndId;";
    private static final String RIGHTS = "Lnet/minecraft/server/permissions/LevelBasedPermissionSet;";
    private static final String ADDRESS = "Ljava/net/SocketAddress;";
    private static final ClassDesc HOOKS = ClassDesc.of(AgentHooks.class.getName());

    private Agent() {}

    public static void premain(String args, Instrumentation instrumentation) {
        GuardAgent.install(instrumentation);
        instrumentation.addTransformer(new Transformer());
    }

    /**
     * OptiFine on its own runs the game in LaunchWrapper's class loader, which defines the
     * game's classes itself from the class path; that path does not hold this jar, so the
     * calls a rewritten class makes would not resolve and the game stops at its first
     * screen. That loader is given this jar once, before a rewritten class is returned.
     */
    static void reach(ClassLoader loader) {
        if (loader == null || !"net.minecraft.launchwrapper.LaunchClassLoader".equals(loader.getClass().getName())
                || loader.getResource(AgentHooks.class.getName().replace('.', '/') + ".class") != null) {
            return;
        }
        try {
            URL jar = Agent.class.getProtectionDomain().getCodeSource().getLocation();
            loader.getClass().getMethod("addURL", URL.class).invoke(loader, jar);
        } catch (ReflectiveOperationException | RuntimeException e) {
            System.err.println("Fenek Skins: LaunchWrapper did not take the agent (" + e.getClass().getSimpleName() + ")");
        }
    }

    static final class Transformer implements ClassFileTransformer {
        @Override
        public byte[] transform(ClassLoader loader, String name, Class<?> redefined,
                ProtectionDomain domain, byte[] bytes) {
            byte[] out = rewritten(loader, name, bytes);
            if (out != null) {
                reach(loader);
            }
            return out;
        }

        private static byte[] rewritten(ClassLoader loader, String name, byte[] bytes) {
            if (name == null) {
                return null;
            }
            try {
                switch (name) {
                    case TARGET:
                        return hook(bytes);
                    case LISTENER:
                        return local(bytes);
                    case LOGIN:
                        return auth(bytes);
                    case INTEGRATED:
                        return integrated(bytes);
                    case PLAYERS:
                        return op(bytes);
                    case CHAT:
                        return chat(bytes, loader);
                    case CHAT_SCREEN:
                        return clicks(bytes);
                    case WATCHDOG:
                        return closing(bytes);
                    case GUI:
                    case MINECRAFT:
                        return screens(bytes);
                    case PAUSE:
                        return menu(bytes, "pauseMenu");
                    case LAN:
                    case LAN_OPTIONS:
                    case WORLD_OPTIONS:
                        return menu(bytes, "lanMenu");
                    case AVATAR:
                        return glowLayer(bytes);
                    case CAPE:
                        return glowCape(bytes);
                    default:
                        return null;
                }
            } catch (RuntimeException e) {
                // The game runs unchanged rather than not at all; the invite door stays shut.
                System.err.println("Fenek Skins: a class left unchanged (" + e.getClass().getSimpleName() + ")");
                return null;
            }
        }
    }

    /** {@code PlayerInfo} with {@code getSkin()} passing each result through the hook. */
    static byte[] hook(byte[] bytes) {
        return returns(bytes, "getSkin", "()" + SKIN, Opcode.ARETURN, true, "skin",
                "(" + SKIN + "L" + TARGET + ";)" + SKIN, null);
    }

    /** {@code ServerConnectionListener.startMemoryChannel()}: the world the door is for. */
    static byte[] local(byte[] bytes) {
        return returns(bytes, "startMemoryChannel", "()" + ADDRESS, Opcode.ARETURN, true, "local",
                "(" + ADDRESS + "L" + LISTENER + ";)" + ADDRESS, null);
    }

    /** Each {@code usesAuthentication()} in the login listener asks the door too. */
    static byte[] auth(byte[] bytes) {
        AtomicInteger sites = new AtomicInteger();
        MethodTypeDesc type = MethodTypeDesc.ofDescriptor("(ZL" + LOGIN + ";)Z");
        byte[] out = rewrite(bytes, method -> (method.flags().flagsMask() & ClassFile.ACC_STATIC) == 0,
                (code, element) -> {
                    code.with(element);
                    if (element instanceof InvokeInstruction call && call.owner().asInternalName().equals(SERVER)
                            && call.name().equalsString("usesAuthentication") && call.typeSymbol().descriptorString().equals("()Z")) {
                        code.aload(0);
                        code.invokestatic(HOOKS, "auth", type);
                        sites.incrementAndGet();
                    }
                });
        if (sites.get() == 0) {
            return null;
        }
        Invite.hook(Invite.AUTH);
        return out;
    }

    /**
     * {@code IntegratedServer}: published while the door is open, and no rights for its guests.
     * From 26.3 it answers a player's rights itself; 26.1 and 26.2 leave that to the server,
     * which asks {@code PlayerList.isOp} ({@link #op}), so there the rights need no hook.
     */
    static byte[] integrated(byte[] bytes) {
        byte[] published = returns(bytes, "isPublished", "()Z", Opcode.IRETURN, false, "published", "(Z)Z", null);
        if (published == null) {
            return null;
        }
        String rights = "(" + NAME + ")" + RIGHTS;
        if (!declares(published, "getProfilePermissions", rights)) {
            // Only a game without the method at all (26.1, 26.2) goes without the hook: one
            // whose method changed its types would keep the guest's rights, so the door stays shut.
            if (declaresAny(published, "getProfilePermissions")) {
                return null;
            }
            Invite.hook(Invite.PUBLISHED);
            Invite.hook(Invite.PERMISSIONS);
            return published;
        }
        byte[] both = returns(published, "getProfilePermissions", rights, Opcode.ARETURN, false,
                "permissions", "(" + RIGHTS + NAME + ")" + RIGHTS, 1);
        if (both == null) {
            return null;
        }
        Invite.hook(Invite.PUBLISHED);
        Invite.hook(Invite.PERMISSIONS);
        return both;
    }

    /** {@code PlayerList.isOp}: never for a guest of the door. */
    static byte[] op(byte[] bytes) {
        byte[] out = returns(bytes, "isOp", "(" + NAME + ")Z", Opcode.IRETURN, false, "op", "(Z" + NAME + ")Z", 1);
        if (out != null) {
            Invite.hook(Invite.OP);
        }
        return out;
    }

    /**
     * {@code ChatComponent.addClientSystemMessage}: the screenshot line gets [Copy] and
     * [To a friend] on its way in. They are offered only with the chat screen's click hook sure to go
     * in too: that class, read from the same loader, has the call it rewrites.
     */
    static byte[] chat(byte[] bytes, ClassLoader loader) {
        AtomicInteger sites = new AtomicInteger();
        MethodTypeDesc type = MethodTypeDesc.ofDescriptor("(" + COMPONENT + "L" + CHAT + ";)" + COMPONENT);
        ClassFile files = ClassFile.of();
        byte[] out = files.transformClass(files.parse(bytes), ClassTransform.transformingMethodBodies(
                model -> model.methodName().equalsString("addClientSystemMessage")
                        && model.methodType().equalsString("(" + COMPONENT + ")V"),
                new CodeTransform() {
                    @Override
                    public void atStart(CodeBuilder code) {
                        code.aload(1);
                        code.aload(0);
                        code.invokestatic(HOOKS, "shot", type);
                        code.astore(1);
                        sites.incrementAndGet();
                    }

                    @Override
                    public void accept(CodeBuilder code, CodeElement element) {
                        code.with(element);
                    }
                }));
        if (sites.get() == 0) {
            return safe(bytes);
        }
        byte[] screen = resource(loader, CHAT_SCREEN);
        if (screen != null && clicks(screen) != null) {
            Shots.hooked();
        }
        byte[] safe = safe(out);
        return safe == null ? out : safe;
    }

    /**
     * The safe chat: the server's lines ({@code addServerSystemMessage}) and the
     * players' ({@code addPlayerMessage}) pass through a hook first thing; null if neither
     * method is there.
     */
    static byte[] safe(byte[] bytes) {
        byte[] server = entry(bytes, "addServerSystemMessage", "safeServer");
        byte[] player = entry(server == null ? bytes : server, "addPlayerMessage", "safePlayer");
        return player != null ? player : server;
    }

    /** The first argument, a component, of each method so named passes through the hook. */
    private static byte[] entry(byte[] bytes, String method, String hook) {
        AtomicInteger sites = new AtomicInteger();
        MethodTypeDesc type = MethodTypeDesc.ofDescriptor("(" + COMPONENT + "L" + CHAT + ";)" + COMPONENT);
        ClassFile files = ClassFile.of();
        byte[] out = files.transformClass(files.parse(bytes), ClassTransform.transformingMethodBodies(
                model -> model.methodName().equalsString(method)
                        && model.methodType().stringValue().startsWith("(" + COMPONENT)
                        && model.methodType().stringValue().endsWith(")V")
                        && (model.flags().flagsMask() & ClassFile.ACC_STATIC) == 0,
                new CodeTransform() {
                    @Override
                    public void atStart(CodeBuilder code) {
                        code.aload(1);
                        code.aload(0);
                        code.invokestatic(HOOKS, hook, type);
                        code.astore(1);
                        sites.incrementAndGet();
                    }

                    @Override
                    public void accept(CodeBuilder code, CodeElement element) {
                        code.with(element);
                    }
                }));
        return sites.get() == 0 ? null : out;
    }

    /**
     * {@code setScreen} of {@code Minecraft} (up to 26.1.2) or {@code Gui} (from 26.2):
     * "Connection lost" from a room world that restarts becomes "The world is restarting…"
     *
     */
    static byte[] screens(byte[] bytes) {
        AtomicInteger sites = new AtomicInteger();
        MethodTypeDesc type = MethodTypeDesc.ofDescriptor("(" + SCREEN + "Ljava/lang/Object;)" + SCREEN);
        ClassFile files = ClassFile.of();
        byte[] out = files.transformClass(files.parse(bytes), ClassTransform.transformingMethodBodies(
                model -> model.methodName().equalsString("setScreen")
                        && model.methodType().equalsString("(" + SCREEN + ")V")
                        && (model.flags().flagsMask() & ClassFile.ACC_STATIC) == 0,
                new CodeTransform() {
                    @Override
                    public void atStart(CodeBuilder code) {
                        code.aload(1);
                        code.aload(0);
                        code.invokestatic(HOOKS, "restart", type);
                        code.astore(1);
                        sites.incrementAndGet();
                    }

                    @Override
                    public void accept(CodeBuilder code, CodeElement element) {
                        code.with(element);
                    }
                }));
        return sites.get() == 0 ? null : out;
    }

    /** A menu's {@code init} ends in the hook that adds "Invite friends". */
    static byte[] menu(byte[] bytes, String hook) {
        return returns(bytes, "init", "()V", Opcode.RETURN, true, hook, "(" + SCREEN + ")V", null);
    }

    /**
     * {@code ClientShutdownWatchdog}: the world has {@link Closing#SECONDS} to save while the
     * game closes, as the loaders' {@code ClientShutdownWatchdogMixin} gives it.
     */
    static byte[] closing(byte[] bytes) {
        AtomicInteger sites = new AtomicInteger();
        byte[] out = rewrite(bytes, model -> model.methodName().equalsString("<clinit>"), (code, element) -> {
            if (element instanceof ConstantInstruction constant && Long.valueOf(15L).equals(constant.constantValue())) {
                code.loadConstant(Math.max(15L, Closing.SECONDS));
                sites.incrementAndGet();
            } else {
                code.with(element);
            }
        });
        return sites.get() == 0 ? null : out;
    }

    /** {@code ChatScreen}: the clicked word's event passes through the hook, which takes ours away. */
    static byte[] clicks(byte[] bytes) {
        AtomicInteger sites = new AtomicInteger();
        MethodTypeDesc type = MethodTypeDesc.ofDescriptor("(" + CLICK + ")" + CLICK);
        byte[] out = rewrite(bytes, method -> (method.flags().flagsMask() & ClassFile.ACC_STATIC) == 0,
                (code, element) -> {
                    code.with(element);
                    if (element instanceof InvokeInstruction call && call.owner().asInternalName().equals(STYLE)
                            && call.name().equalsString("getClickEvent")
                            && call.typeSymbol().descriptorString().equals("()" + CLICK)) {
                        code.invokestatic(HOOKS, "clicked", type);
                        sites.incrementAndGet();
                    }
                });
        return sites.get() == 0 ? null : out;
    }

    /**
     * {@code AvatarRenderer}'s constructors end by adding the layers that draw cosmetics
     * and what glows in the dark, as the loaders' {@code AvatarRendererMixin} does.
     */
    static byte[] glowLayer(byte[] bytes) {
        AtomicInteger sites = new AtomicInteger();
        ClassDesc self = ClassDesc.ofInternalName(AVATAR);
        byte[] out = rewrite(bytes, model -> model.methodName().equalsString("<init>"), (code, element) -> {
            if (element instanceof ReturnInstruction) {
                for (String hook : new String[] {"decorLayer", "glowLayer"}) {
                    code.aload(0);
                    code.aload(0);
                    code.invokestatic(HOOKS, hook, MethodTypeDesc.ofDescriptor("(Ljava/lang/Object;)" + LAYER));
                    code.invokevirtual(self, "addLayer", MethodTypeDesc.ofDescriptor("(" + LAYER + ")Z"));
                    code.pop();
                }
                sites.incrementAndGet();
            }
            code.with(element);
        });
        return sites.get() == 0 ? null : out;
    }

    /**
     * {@code CapeLayer}: the cape drawn through a hook, which draws it again in its glow;
     * in 26.1 and 26.2 with the crumbling overlay their call has after it.
     */
    static byte[] glowCape(byte[] bytes) {
        AtomicInteger sites = new AtomicInteger();
        MethodTypeDesc type = MethodTypeDesc.ofDescriptor("(L" + COLLECTOR + ";" + SUBMIT_MODEL.substring(1));
        MethodTypeDesc crumbling = MethodTypeDesc.ofDescriptor("(L" + COLLECTOR + ";"
                + SUBMIT_MODEL.substring(1, SUBMIT_MODEL.length() - 2) + "Ljava/lang/Object;)V");
        byte[] out = rewrite(bytes, model -> model.methodName().equalsString("submit")
                && (model.flags().flagsMask() & ClassFile.ACC_BRIDGE) == 0, (code, element) -> {
                    String called = element instanceof InvokeInstruction call
                            && call.owner().asInternalName().equals(COLLECTOR) && call.name().equalsString("submitModel")
                            ? call.typeSymbol().descriptorString() : null;
                    if (SUBMIT_MODEL.equals(called)) {
                        code.invokestatic(HOOKS, "cape", type);
                        sites.incrementAndGet();
                    } else if (SUBMIT_MODEL_CRUMBLING.equals(called)) {
                        code.invokestatic(HOOKS, "capeWithCrumbling", crumbling);
                        sites.incrementAndGet();
                    } else {
                        code.with(element);
                    }
                });
        return sites.get() == 0 ? null : out;
    }

    /** A class's bytes as the loader has them, without loading it; null if not there. */
    private static byte[] resource(ClassLoader loader, String name) {
        ClassLoader from = loader == null ? ClassLoader.getSystemClassLoader() : loader;
        try (InputStream in = from.getResourceAsStream(name + ".class")) {
            return in == null ? null : in.readAllBytes();
        } catch (IOException e) {
            return null;
        }
    }

    /**
     * The class with each return of one method passing its value through a hook, which also
     * gets {@code this} ({@code self}) and the argument in local {@code argument}; null if the
     * method is not there.
     */
    private static byte[] returns(byte[] bytes, String method, String descriptor, Opcode opcode, boolean self,
            String hook, String hookDescriptor, Integer argument) {
        AtomicInteger sites = new AtomicInteger();
        MethodTypeDesc type = MethodTypeDesc.ofDescriptor(hookDescriptor);
        byte[] out = rewrite(bytes, model -> model.methodName().equalsString(method)
                && model.methodType().equalsString(descriptor), (code, element) -> {
                    if (element instanceof ReturnInstruction ret && ret.opcode() == opcode) {
                        if (self) {
                            code.aload(0);
                        }
                        if (argument != null) {
                            code.aload(argument);
                        }
                        code.invokestatic(HOOKS, hook, type);
                        sites.incrementAndGet();
                    }
                    code.with(element);
                });
        return sites.get() == 0 ? null : out;
    }

    /** Whether the class itself has this method. */
    private static boolean declares(byte[] bytes, String name, String descriptor) {
        return ClassFile.of().parse(bytes).methods().stream()
                .anyMatch(m -> m.methodName().equalsString(name) && m.methodType().equalsString(descriptor));
    }

    private static boolean declaresAny(byte[] bytes, String name) {
        return ClassFile.of().parse(bytes).methods().stream().anyMatch(m -> m.methodName().equalsString(name));
    }

    private static byte[] rewrite(byte[] bytes, Predicate<MethodModel> methods, BiConsumer<CodeBuilder, CodeElement> edit) {
        ClassFile files = ClassFile.of();
        return files.transformClass(files.parse(bytes), ClassTransform.transformingMethodBodies(methods, edit::accept));
    }
}
