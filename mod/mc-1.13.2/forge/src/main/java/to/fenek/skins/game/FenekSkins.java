package to.fenek.skins.game;

import to.fenek.skins.core.Api;
import to.fenek.skins.core.Decor;
import to.fenek.skins.core.DecorModel;
import to.fenek.skins.core.DiskCache;
import to.fenek.skins.core.Glow;
import to.fenek.skins.core.Nicks;
import to.fenek.skins.core.Profile;
import to.fenek.skins.core.Rules;
import to.fenek.skins.core.SkinImage;
import to.fenek.skins.core.Skins;
import to.fenek.skins.core.Texture;
import to.fenek.skins.probe.Probe;
import to.fenek.skins.rejoin.RejoinWatch;
import to.fenek.skins.touch.Touch;
import com.mojang.authlib.GameProfile;
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiMainMenu;
import net.minecraft.client.gui.GuiScreen;
import net.minecraft.client.network.NetworkPlayerInfo;
import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.client.renderer.texture.NativeImage;
import net.minecraft.entity.player.EntityPlayer;
import net.minecraft.util.ResourceLocation;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/**
 * The game's side of Fenek Skins for Forge 1.13.2, in MCP names (1.13.2 has
 * no Mojang names): mc-1.16.5-1.20.1's layer with this release's names. Turns loaded
 * PNGs into textures (one per frame) and hands them out through the coremod's hooks on
 * {@code NetworkPlayerInfo}'s getters. Nothing about players is logged.
 */
public final class FenekSkins implements Skins.Sink {
    public static final String ID = "fenekskins";
    private static final Logger LOG = LogManager.getLogger("Fenek Skins");
    private static volatile FenekSkins instance;

    private final Skins skins;
    /** Nick key → what that player wears, ready to draw. Written on the render thread. */
    private final Map<String, Worn> worn = new ConcurrentHashMap<>();
    /** Nick key → that player's cosmetics, ready to draw. Written on the main thread. */
    private final Map<String, List<WornDecor>> decor = new ConcurrentHashMap<>();
    /** Texture hash → its frames and how many players wear it. Render thread only. */
    private final Map<String, Registered> registered = new HashMap<>();
    /**
     * A frame → its glow, for the frames that have one: what {@code GlowLayer} draws
     * over the player in the dark. Render thread only.
     */
    private final Map<ResourceLocation, ResourceLocation> glows = new HashMap<>();

    private static final class Registered {
        final ResourceLocation[] frames;
        /** Per frame, its glow or null. */
        final ResourceLocation[] glows;
        int users;

        Registered(ResourceLocation[] frames, ResourceLocation[] glows) {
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
    public static synchronized void start(Path gameDir, String version) {
        if (instance == null) {
            instance = new FenekSkins(gameDir, version);
            // "Find the culprit in this world": opens it and tells its ticks, if asked.
            SearchWorld search = new SearchWorld(Minecraft::getInstance, task -> Minecraft.getInstance().addScheduledTask(task));
            Probe.world(search, search);
            // "Find the culprit": says when the menu is shown, if the launcher asks.
            Probe.start(Minecraft::getInstance, GuiScreen.class, null, GuiMainMenu.class);
            // Parental control: the minutes left above the hotbar, then the game closes.
            SafeLine.start();
            // "Connection to the world lost": a room's world is waited for and joined again.
            RejoinWatch.start(new RestartWatch(Minecraft::getInstance, task -> Minecraft.getInstance().addScheduledTask(task)));
            // Buttons by the player's state on a phone (stage 4), if the launcher asks.
            Touch.start(new TouchLook(Minecraft::getInstance, p -> p.abilities.isFlying, EntityPlayer::isPassenger));
        }
    }

    /** Hook for the skin's texture: ours when the player wears one, else the game's. */
    public static ResourceLocation skin(ResourceLocation vanilla, NetworkPlayerInfo info) {
        Worn worn = worn(info);
        ResourceLocation skin = worn == null ? null : worn.skinNow(System.currentTimeMillis());
        return skin != null ? skin : vanilla;
    }

    /** Hook for the cape, and for the elytra, which wears the cape. */
    public static ResourceLocation cape(ResourceLocation vanilla, NetworkPlayerInfo info) {
        Worn worn = worn(info);
        ResourceLocation cape = worn == null ? null : worn.capeNow(System.currentTimeMillis());
        return cape != null ? cape : vanilla;
    }

    /** Hook for the model: "slim" or "default". */
    public static String model(String vanilla, NetworkPlayerInfo info) {
        Worn worn = worn(info);
        if (worn == null || worn.skin == null) {
            return vanilla;
        }
        return worn.skin.slim ? "slim" : "default";
    }

    private static Worn worn(NetworkPlayerInfo info) {
        FenekSkins self = instance;
        GameProfile profile = info == null ? null : info.getGameProfile();
        if (self == null || profile == null) {
            return null;
        }
        String nick = profile.getName();
        if (!Nicks.ours(nick, profile.getId(), profile.getProperties().containsKey("textures"))) {
            return null;
        }
        self.skins.want(nick);
        return self.worn.get(Nicks.key(nick));
    }

    /**
     * The glow of a texture the game draws (a frame of ours), or null when it has none: then
     * nothing of it glows.
     */
    public static ResourceLocation glow(ResourceLocation texture) {
        FenekSkins self = instance;
        return self == null || texture == null || self.glows.isEmpty() ? null : self.glows.get(texture);
    }

    @Override
    public void ready(String key, Profile profile, byte[] skin, byte[] cape) {
        Minecraft.getInstance().addScheduledTask(() -> {
            Worn before = worn.get(key);
            ResourceLocation[] skinFrames = profile.skin == null ? null : take(profile.skin, skin);
            ResourceLocation[] capeFrames = profile.cape == null ? null : take(profile.cape, cape);
            worn.put(key, new Worn(skinFrames == null ? null : profile.skin, skinFrames,
                    capeFrames == null ? null : profile.cape, capeFrames));
            drop(before);
        });
    }

    @Override
    public void gone(String key) {
        Minecraft.getInstance().addScheduledTask(() -> {
            drop(worn.remove(key));
            dropDecor(decor.remove(key));
        });
    }

    @Override
    public void decor(String key, Profile profile, List<DecorModel> models, List<byte[]> textures) {
        Minecraft.getInstance().addScheduledTask(() -> {
            List<WornDecor> made = new ArrayList<>();
            for (int i = 0; i < profile.decor.size(); i++) {
                Decor one = profile.decor.get(i);
                ResourceLocation[] frames = take(one.texture, textures.get(i));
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
     * The cosmetics of this player, or an empty list. Only players who get our skin wear them
     * ({@link Nicks#ours}): a Microsoft player with a launcher player's nick keeps their own
     * look. Main thread only.
     */
    public static List<WornDecor> decorOf(GameProfile profile) {
        FenekSkins self = instance;
        String nick = profile == null ? null : profile.getName();
        if (self == null || nick == null || self.decor.isEmpty()
                || !Nicks.ours(nick, profile.getId(), profile.getProperties().containsKey("textures"))) {
            return Collections.emptyList();
        }
        List<WornDecor> list = self.decor.get(Nicks.key(nick));
        return list == null ? Collections.<WornDecor>emptyList() : list;
    }

    /** The frames of a texture, registered once however many players wear it. */
    private ResourceLocation[] take(Texture texture, byte[] png) {
        Registered known = registered.get(texture.key());
        if (known == null) {
            ResourceLocation[][] made = register(texture, png);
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
            for (ResourceLocation frame : known.frames) {
                glows.remove(frame);
                Minecraft.getInstance().getTextureManager().deleteTexture(frame);
            }
            for (ResourceLocation glow : known.glows) {
                if (glow != null) {
                    Minecraft.getInstance().getTextureManager().deleteTexture(glow);
                }
            }
        }
    }

    /**
     * Decodes a checked PNG and registers each frame as a texture, and each frame's glow
     * where its mask lights anything: the frames, then the glows (null where none).
     * Null if it cannot be.
     */
    private static ResourceLocation[][] register(Texture texture, byte[] png) {
        ResourceLocation[] frames = new ResourceLocation[texture.frames];
        ResourceLocation[] glows = new ResourceLocation[texture.frames];
        try (NativeImage image = NativeImage.read(new ByteArrayInputStream(png))) {
            if (image.getWidth() != texture.width || image.getHeight() != texture.height) {
                return null;
            }
            int width = texture.width;
            int height = texture.frameHeight();
            byte[] mask = Glow.mask(png, texture.width, texture.height);
            for (int f = 0; f < texture.frames; f++) {
                int[] argb = new int[width * height];
                for (int y = 0; y < height; y++) {
                    for (int x = 0; x < width; x++) {
                        argb[y * width + x] = abgrToArgb(image.getPixelRGBA(x, f * height + y));
                    }
                }
                int frameHeight = height;
                int[] lit = mask == null ? null : Glow.asAlpha(mask, f * width * height, width * height);
                if (texture.kind == Rules.Kind.SKIN) {
                    if (height * 2 == width) {
                        argb = SkinImage.upgradeLegacy(argb, width);
                        lit = lit == null ? null : SkinImage.upgradeLegacy(lit, width);
                        frameHeight = width;
                    }
                    SkinImage.opaqueInnerLayer(argb, width);
                }
                String name = texture.kind.name().toLowerCase(Locale.ROOT) + "/" + texture.hash + "/" + f;
                frames[f] = new ResourceLocation(ID, name);
                register(frames[f], image(argb, width, frameHeight));
                int[] glow = lit == null ? null : Glow.frame(argb, Glow.fromAlpha(lit));
                if (glow != null) {
                    glows[f] = new ResourceLocation(ID, "glow/" + name);
                    register(glows[f], image(glow, width, frameHeight));
                }
            }
            return new ResourceLocation[][] {frames, glows};
        } catch (IOException | RuntimeException e) {
            LOG.warn("A texture could not be used: {}", e.getClass().getSimpleName());
            // The frames registered before it failed go too.
            for (int f = 0; f < frames.length; f++) {
                if (frames[f] != null) {
                    Minecraft.getInstance().getTextureManager().deleteTexture(frames[f]);
                }
                if (glows[f] != null) {
                    Minecraft.getInstance().getTextureManager().deleteTexture(glows[f]);
                }
            }
            return null;
        }
    }

    /** NativeImage keeps pixels as ABGR; the same swap turns ARGB back. */
    private static int abgrToArgb(int pixel) {
        return (pixel & 0xFF00FF00) | (pixel & 0x00FF0000) >>> 16 | (pixel & 0x000000FF) << 16;
    }

    private static void register(ResourceLocation id, NativeImage image) {
        Minecraft.getInstance().getTextureManager().loadTexture(id, new DynamicTexture(image));
    }

    private static NativeImage image(int[] argb, int width, int height) {
        NativeImage image = new NativeImage(width, height, true);
        for (int y = 0; y < height; y++) {
            for (int x = 0; x < width; x++) {
                image.setPixelRGBA(x, y, abgrToArgb(argb[y * width + x]));
            }
        }
        return image;
    }
}
