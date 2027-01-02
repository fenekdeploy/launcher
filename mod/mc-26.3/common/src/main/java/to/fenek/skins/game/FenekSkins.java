package to.fenek.skins.game;

import to.fenek.skins.core.Api;
import to.fenek.skins.core.Decor;
import to.fenek.skins.core.DecorModel;
import to.fenek.skins.core.DiskCache;
import to.fenek.skins.core.Glow;
import to.fenek.skins.core.Nicks;
import to.fenek.skins.core.Png;
import to.fenek.skins.core.Profile;
import to.fenek.skins.core.Rules;
import to.fenek.skins.core.SkinImage;
import to.fenek.skins.core.Skins;
import to.fenek.skins.core.Texture;
import to.fenek.skins.probe.Probe;
import to.fenek.skins.touch.Cover;
import to.fenek.skins.touch.Touch;
import com.mojang.authlib.GameProfile;
import com.mojang.blaze3d.platform.NativeImage;
import java.io.IOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.events.ContainerEventHandler;
import net.minecraft.client.gui.components.events.GuiEventListener;
import net.minecraft.client.gui.screens.AccessibilityOnboardingScreen;
import net.minecraft.client.gui.screens.Overlay;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.client.server.IntegratedServer;
import net.minecraft.core.ClientAsset;
import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.player.PlayerModelType;
import net.minecraft.world.entity.player.PlayerSkin;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.phys.EntityHitResult;
import net.minecraft.world.phys.HitResult;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * The game's side of Fenek Skins for Minecraft 26.3, shared by every loader:
 * turns loaded PNGs into textures (one per frame) and swaps them into a player's skin.
 * Nothing about players is logged.
 */
public final class FenekSkins implements Skins.Sink {
    public static final String ID = "fenekskins";
    /** A skin up to this size (its whole strip of frames) is given to other mods as a file. */
    private static final long FILE_PIXELS = 1024 * 1024;
    private static final Logger LOG = LoggerFactory.getLogger("Fenek Skins");
    private static FenekSkins instance;

    private final Skins skins;
    /** Nick key → what that player wears, ready to draw. Written on the render thread. */
    private final Map<String, Worn> worn = new ConcurrentHashMap<>();
    /** Nick key → that player's cosmetics, ready to draw. Written on the render thread. */
    private final Map<String, List<WornDecor>> decor = new ConcurrentHashMap<>();
    /** Texture hash → its frames and how many players wear it. Render thread only. */
    private final Map<String, Registered> registered = new HashMap<>();
    /**
     * A frame → its glow, for the frames that have one: what {@code GlowLayer} draws
     * again at full light. Render thread only.
     */
    private final Map<Identifier, Identifier> glows = new HashMap<>();

    /** The light the game draws a glowing pixel with: block and sky light 15. */
    public static final int FULL_LIGHT = 0xF000F0;

    private static final class Registered {
        final Identifier[] frames;
        /** Per frame, its glow or null. */
        final Identifier[] glows;
        int users;

        Registered(Identifier[] frames, Identifier[] glows) {
            this.frames = frames;
            this.glows = glows;
        }
    }

    private FenekSkins(Path gameDir, String version) {
        DiskCache cache = new DiskCache(gameDir.resolve(".fenek-skins"));
        cache.tidy();
        this.skins = new Skins(Api.fromSystem(version), cache, this);
    }

    /** Called once by the loader's entry point. */
    public static void start(Path gameDir, String version) {
        if (instance == null) {
            instance = new FenekSkins(gameDir, version);
            // "Find the culprit in this world": the world's ticks, if the launcher asks.
            Probe.world(() -> {
                IntegratedServer server = Minecraft.getInstance().getSingleplayerServer();
                return server == null ? -1 : server.getTickCount();
            });
            // "Find the culprit": says when the menu is shown, if the launcher asks.
            Probe.start(Minecraft::getInstance, Screen.class, Overlay.class, TitleScreen.class,
                AccessibilityOnboardingScreen.class);
            // Parental control: the minutes left above the hotbar, then the game closes.
            SafeLine.start();
            // Buttons by the player's state on a phone (stage 4), if the launcher asks.
            Touch.start(new Touch.Look() {
                @Override
                public boolean water() {
                    LocalPlayer p = Minecraft.getInstance().player;
                    return p != null && p.isInWater();
                }

                @Override
                public boolean flying() {
                    LocalPlayer p = Minecraft.getInstance().player;
                    return p != null && p.getAbilities().flying;
                }

                @Override
                public boolean riding() {
                    LocalPlayer p = Minecraft.getInstance().player;
                    return p != null && p.isPassenger();
                }

                @Override
                public boolean mob() {
                    HitResult hit = Minecraft.getInstance().hitResult;
                    return hit instanceof EntityHitResult && ((EntityHitResult) hit).getEntity() instanceof LivingEntity;
                }

                // Where an open container's slots are, for the arrow in the menus. The
                // open screen is the client's in 1.21.11 and its GUI's in 26.x: found by type.
                @Override
                public Object container() {
                    Screen screen = (Screen) Probe.held(Minecraft.getInstance(), Screen.class);
                    return screen instanceof AbstractContainerScreen ? screen : null;
                }

                @Override
                public Class<?> containerClass() {
                    return AbstractContainerScreen.class;
                }

                @Override
                public int[] gui() {
                    // A screen's size is the menus' size; the window's getter came in 1.15.
                    Screen screen = (Screen) Probe.held(Minecraft.getInstance(), Screen.class);
                    return screen == null ? null : new int[] {screen.width, screen.height};
                }

                // What the open menu has to press, for the phone's own keys to step aside.
                @Override
                public Object screen() {
                    return Probe.held(Minecraft.getInstance(), Screen.class);
                }

                @Override
                public void parts(Object screen, List<Cover.Part> into) {
                    Cover.read(screen, GuiEventListener.class, ContainerEventHandler.class, into);
                }

                @Override
                public int[] slots(Object container) {
                    List<Slot> slots = ((AbstractContainerScreen<?>) container).getMenu().slots;
                    int[] out = new int[slots.size() * 2];
                    int n = 0;
                    for (Slot slot : slots) {
                        if (slot.isActive()) {
                            out[n++] = slot.x;
                            out[n++] = slot.y;
                        }
                    }
                    return Arrays.copyOf(out, n);
                }
            });
        }
    }

    /** The skin to draw for a player: ours when they wear one, else the game's. */
    public static PlayerSkin skin(GameProfile profile, PlayerSkin vanilla) {
        FenekSkins self = instance;
        if (self == null || vanilla == null) {
            return vanilla;
        }
        String nick = profile.name();
        if (!Nicks.ours(nick, profile.id(), profile.properties().containsKey("textures"))) {
            return vanilla;
        }
        self.skins.want(nick);
        Worn worn = self.worn.get(Nicks.key(nick));
        if (worn == null) {
            return vanilla;
        }
        long now = System.currentTimeMillis();
        Identifier skin = worn.skinNow(now);
        Identifier cape = worn.capeNow(now);
        return new PlayerSkin(
                skin != null ? new ClientAsset.ResourceTexture(skin, skin) : vanilla.body(),
                cape != null ? new ClientAsset.ResourceTexture(cape, cape) : vanilla.cape(),
                cape != null ? new ClientAsset.ResourceTexture(cape, cape) : vanilla.elytra(),
                skin != null ? (worn.skin.slim ? PlayerModelType.SLIM : PlayerModelType.WIDE) : vanilla.model(),
                vanilla.secure());
    }

    /**
     * The glow of a texture the game draws (a frame of ours), or null when it has none: then
     * nothing is drawn again. Called by the render layers on the render thread.
     */
    public static Identifier glow(Identifier texture) {
        FenekSkins self = instance;
        return self == null || texture == null || self.glows.isEmpty() ? null : self.glows.get(texture);
    }

    @Override
    public void ready(String key, Profile profile, byte[] skin, byte[] cape) {
        Minecraft.getInstance().execute(() -> {
            Worn before = worn.get(key);
            Identifier[] skinFrames = profile.skin == null ? null : take(profile.skin, skin);
            Identifier[] capeFrames = profile.cape == null ? null : take(profile.cape, cape);
            worn.put(key, new Worn(skinFrames == null ? null : profile.skin, skinFrames,
                    capeFrames == null ? null : profile.cape, capeFrames));
            drop(before);
        });
    }

    @Override
    public void gone(String key) {
        Minecraft.getInstance().execute(() -> {
            drop(worn.remove(key));
            dropDecor(decor.remove(key));
        });
    }

    @Override
    public void decor(String key, Profile profile, List<DecorModel> models, List<byte[]> textures) {
        Minecraft.getInstance().execute(() -> {
            List<WornDecor> made = new ArrayList<>();
            for (int i = 0; i < profile.decor.size(); i++) {
                Decor one = profile.decor.get(i);
                Identifier[] frames = take(one.texture, textures.get(i));
                if (frames != null) {
                    made.add(new WornDecor(one, models.get(i), frames));
                }
            }
            List<WornDecor> before = made.isEmpty() ? decor.remove(key) : decor.put(key, made);
            dropDecor(before);
        });
    }

    private void dropDecor(List<WornDecor> list) {
        if (list != null) {
            for (WornDecor one : list) {
                release(one.decor.texture);
            }
        }
    }

    /**
     * The cosmetics of the player behind this entity, or an empty list. Called by the render
     * layer on the render thread.
     * Only players who get our skin wear them ({@link Nicks#ours}): a Microsoft player with a
     * launcher player's nick keeps their own look.
     */
    public static List<WornDecor> decorOf(GameProfile profile) {
        FenekSkins self = instance;
        String nick = profile == null ? null : profile.name();
        if (self == null || nick == null || self.decor.isEmpty()
                || !Nicks.ours(nick, profile.id(), profile.properties().containsKey("textures"))) {
            return java.util.Collections.emptyList();
        }
        List<WornDecor> list = self.decor.get(Nicks.key(nick));
        return list == null ? java.util.Collections.<WornDecor>emptyList() : list;
    }

    /** The frames of a texture, registered once however many players wear it. */
    private Identifier[] take(Texture texture, byte[] png) {
        Registered known = registered.get(texture.key());
        if (known == null) {
            Identifier[][] made = register(texture, png);
            if (made == null) {
                return null;
            }
            known = new Registered(made[0], made[1]);
            registered.put(texture.key(), known);
            for (int f = 0; f < made[0].length; f++) {
                if (made[1][f] != null) {
                    glows.put(made[0][f], made[1][f]);
                }
            }
        }
        known.users++;
        return known.frames;
    }

    private void drop(Worn worn) {
        if (worn == null) {
            return;
        }
        release(worn.skin);
        release(worn.cape);
    }

    private void release(Texture texture) {
        Registered known = texture == null ? null : registered.get(texture.key());
        if (known != null && --known.users <= 0) {
            registered.remove(texture.key());
            for (Identifier frame : known.frames) {
                glows.remove(frame);
                Textures.release(frame);
            }
            for (Identifier glow : known.glows) {
                if (glow != null) {
                    Textures.release(glow);
                }
            }
        }
    }

    /**
     * Decodes a checked PNG and registers each frame as a texture, and each frame's glow
     * where its mask lights anything: the frames, then the glows (null where none).
     * Null if it cannot be.
     */
    private static Identifier[][] register(Texture texture, byte[] png) {
        Identifier[] frames = new Identifier[texture.frames];
        Identifier[] glows = new Identifier[texture.frames];
        try (NativeImage image = NativeImage.read(png)) {
            if (image.getWidth() != texture.width || image.getHeight() != texture.height) {
                return null;
            }
            int width = texture.width;
            int height = texture.frameHeight();
            byte[] mask = Glow.mask(png, texture.width, texture.height);
            for (int f = 0; f < texture.frames; f++) {
                int[] argb = pixels(image, texture, f);
                int[] lit = mask == null ? null : Glow.asAlpha(mask, f * width * height, width * height);
                int frameHeight = height;
                if (texture.kind == Rules.Kind.SKIN) {
                    frameHeight = width;
                    lit = lit == null || height == width ? lit : SkinImage.upgradeLegacy(lit, width);
                }
                String name = texture.kind.name().toLowerCase(java.util.Locale.ROOT) + "/" + texture.hash + "/" + f;
                frames[f] = Identifier.fromNamespaceAndPath(ID, name);
                Textures.register(frames[f], image(argb, width, frameHeight));
                if (texture.kind == Rules.Kind.SKIN && (long) width * texture.height <= FILE_PIXELS) {
                    int frame = f;
                    Textures.file(frames[f], () -> file(texture, png, frame));
                }
                int[] glow = lit == null ? null : Glow.frame(argb, Glow.fromAlpha(lit));
                if (glow != null) {
                    glows[f] = Identifier.fromNamespaceAndPath(ID, "glow/" + name);
                    Textures.register(glows[f], image(glow, width, frameHeight));
                }
            }
            return new Identifier[][] {frames, glows};
        } catch (IOException | RuntimeException e) {
            LOG.warn("A texture could not be used: {}", e.getClass().getSimpleName());
            // The frames registered before it failed go too.
            for (int f = 0; f < frames.length; f++) {
                if (frames[f] != null) {
                    Textures.release(frames[f]);
                }
                if (glows[f] != null) {
                    Textures.release(glows[f]);
                }
            }
            return null;
        }
    }

    /** A frame's pixels as the game draws them: a skin always as the square one. */
    private static int[] pixels(NativeImage image, Texture texture, int frame) {
        int width = texture.width;
        int height = texture.frameHeight();
        int[] argb = new int[width * height];
        for (int y = 0; y < height; y++) {
            for (int x = 0; x < width; x++) {
                argb[y * width + x] = image.getPixel(x, frame * height + y);
            }
        }
        if (texture.kind == Rules.Kind.SKIN) {
            if (height * 2 == width) {
                argb = SkinImage.upgradeLegacy(argb, width);
            }
            SkinImage.opaqueInnerLayer(argb, width);
        }
        return argb;
    }

    /** One frame of a skin as a PNG of its own, for another mod ({@link Textures#file}). */
    private static byte[] file(Texture texture, byte[] png, int frame) {
        try (NativeImage image = NativeImage.read(png)) {
            return Png.encode(texture.width, texture.width, pixels(image, texture, frame));
        } catch (IOException | RuntimeException e) {
            return null;
        }
    }

    private static NativeImage image(int[] argb, int width, int height) {
        NativeImage image = new NativeImage(width, height, true);
        for (int y = 0; y < height; y++) {
            for (int x = 0; x < width; x++) {
                image.setPixel(x, y, argb[y * width + x]);
            }
        }
        return image;
    }
}
