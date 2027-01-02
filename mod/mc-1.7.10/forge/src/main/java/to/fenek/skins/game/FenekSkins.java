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
import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import javax.imageio.ImageIO;
import net.minecraft.client.Minecraft;
import net.minecraft.client.entity.AbstractClientPlayer;
import net.minecraft.client.gui.GuiMainMenu;
import net.minecraft.client.gui.GuiScreen;
import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.entity.player.EntityPlayer;
import net.minecraft.util.ResourceLocation;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/**
 * The game's side of Fenek Skins for Minecraft 1.7.10: turns loaded PNGs into
 * textures (one per frame) and hands them to {@code AbstractClientPlayer} through the
 * coremod's hooks. The 1.7.10 player model reads a skin in the format before 1.8 (64×32
 * × k), so a square skin is drawn from its top half; texture coordinates are fractions of
 * the texture, so HD skins just work. 1.7.10 has no slim model. Nothing about players is
 * logged.
 */
public final class FenekSkins implements Skins.Sink {
    public static final String ID = "fenekskins";
    private static final Logger LOG = LogManager.getLogger("Fenek Skins");
    private static volatile FenekSkins instance;

    private final Skins skins;
    /** Nick key → what that player wears, ready to draw. Written on the main thread. */
    private final Map<String, Worn> worn = new ConcurrentHashMap<>();
    /** Nick key → that player's cosmetics, ready to draw. Written on the main thread. */
    private final Map<String, List<WornDecor>> decor = new ConcurrentHashMap<>();
    /** Texture hash → its frames and how many players wear it. Main thread only. */
    private final Map<String, Registered> registered = new HashMap<>();
    /**
     * A frame → its glow, for the frames that have one: what {@code GlowLayer} draws
     * over the player in the dark. Main thread only.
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

    /** Called once by the mod's entry point. */
    public static synchronized void start(Path gameDir, String version) {
        if (instance == null) {
            instance = new FenekSkins(gameDir, version);
            // "Find the culprit in this world": opens it and tells its ticks, if asked.
            SearchWorld search = new SearchWorld(Minecraft::getMinecraft, task -> Minecraft.getMinecraft().func_152344_a(task));
            Probe.world(search, search);
            // "Find the culprit": says when the menu is shown, if the launcher asks.
            Probe.start(Minecraft::getMinecraft, GuiScreen.class, null, GuiMainMenu.class);
            // Parental control: the minutes left above the hotbar, then the game closes.
            SafeLine.start();
            // "Connection to the world lost": a room's world is waited for and joined again.
            RejoinWatch.start(new RestartWatch(Minecraft::getMinecraft, task -> Minecraft.getMinecraft().func_152344_a(task)));
            // Buttons by the player's state on a phone (stage 4), if the launcher asks.
            Touch.start(new TouchLook(Minecraft::getMinecraft, p -> p.capabilities.isFlying, EntityPlayer::isRiding));
        }
    }

    /** Hook for the skin's texture: ours when the player wears one, else the game's. */
    public static ResourceLocation skin(ResourceLocation vanilla, AbstractClientPlayer player) {
        Worn worn = worn(player);
        ResourceLocation skin = worn == null ? null : worn.skinNow(System.currentTimeMillis());
        return skin != null ? skin : vanilla;
    }

    /** Hook for the cape. */
    public static ResourceLocation cape(ResourceLocation vanilla, AbstractClientPlayer player) {
        Worn worn = worn(player);
        ResourceLocation cape = worn == null ? null : worn.capeNow(System.currentTimeMillis());
        return cape != null ? cape : vanilla;
    }

    /** Hook for whether the cape is drawn: also when only ours is there. */
    public static boolean hasCape(boolean vanilla, AbstractClientPlayer player) {
        if (vanilla) {
            return true;
        }
        Worn worn = worn(player);
        return worn != null && worn.capeFrames != null;
    }

    private static Worn worn(AbstractClientPlayer player) {
        FenekSkins self = instance;
        GameProfile profile = player == null ? null : player.getGameProfile();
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

    // 1.7.10's mappings leave addScheduledTask with its SRG name, func_152344_a.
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
        Minecraft.getMinecraft().func_152344_a(() -> {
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
        Minecraft.getMinecraft().func_152344_a(() -> {
            drop(worn.remove(key));
            dropDecor(decor.remove(key));
        });
    }

    @Override
    public void decor(String key, Profile profile, List<DecorModel> models, List<byte[]> textures) {
        Minecraft.getMinecraft().func_152344_a(() -> {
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
                Minecraft.getMinecraft().getTextureManager().deleteTexture(frame);
            }
            for (ResourceLocation glow : known.glows) {
                if (glow != null) {
                    Minecraft.getMinecraft().getTextureManager().deleteTexture(glow);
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
        try {
            BufferedImage image = ImageIO.read(new ByteArrayInputStream(png));
            if (image == null || image.getWidth() != texture.width || image.getHeight() != texture.height) {
                return null;
            }
            int width = texture.width;
            int height = texture.frameHeight();
            byte[] mask = Glow.mask(png, texture.width, texture.height);
            for (int f = 0; f < texture.frames; f++) {
                int[] argb = image.getRGB(0, f * height, width, height, null, 0, width);
                int frameHeight = height;
                int[] lit = mask == null ? null : Glow.asAlpha(mask, f * width * height, width * height);
                if (texture.kind == Rules.Kind.SKIN) {
                    if (height * 2 == width) {
                        argb = SkinImage.upgradeLegacy(argb, width);
                        lit = lit == null ? null : SkinImage.upgradeLegacy(lit, width);
                    }
                    SkinImage.opaqueInnerLayer(argb, width);
                    // The top half is the format before 1.8, all the 1.7.10 model reads.
                    frameHeight = width / 2;
                    argb = Arrays.copyOf(argb, width * frameHeight);
                    lit = lit == null ? null : Arrays.copyOf(lit, width * frameHeight);
                }
                String name = texture.kind.name().toLowerCase(Locale.ROOT) + "/" + texture.hash + "/" + f;
                frames[f] = new ResourceLocation(ID, name);
                register(frames[f], argb, width, frameHeight);
                int[] glow = lit == null ? null : Glow.frame(argb, Glow.fromAlpha(lit));
                if (glow != null) {
                    glows[f] = new ResourceLocation(ID, "glow/" + name);
                    register(glows[f], glow, width, frameHeight);
                }
            }
            return new ResourceLocation[][] {frames, glows};
        } catch (IOException | RuntimeException e) {
            LOG.warn("A texture could not be used: {}", e.getClass().getSimpleName());
            // The frames registered before it failed go too.
            for (int f = 0; f < frames.length; f++) {
                if (frames[f] != null) {
                    Minecraft.getMinecraft().getTextureManager().deleteTexture(frames[f]);
                }
                if (glows[f] != null) {
                    Minecraft.getMinecraft().getTextureManager().deleteTexture(glows[f]);
                }
            }
            return null;
        }
    }

    private static void register(ResourceLocation id, int[] argb, int width, int height) {
        BufferedImage image = new BufferedImage(width, height, BufferedImage.TYPE_INT_ARGB);
        image.setRGB(0, 0, width, height, argb, 0, width);
        Minecraft.getMinecraft().getTextureManager().loadTexture(id, new DynamicTexture(image));
    }
}
