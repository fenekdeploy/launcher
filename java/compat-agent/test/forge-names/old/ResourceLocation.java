package net.minecraft.resources;

/** The game's class of names as OptiFine HD U I6 puts it in: without Forge's own methods. */
public class ResourceLocation {
    private final String name;

    public ResourceLocation(String name) {
        this(name.contains(":") ? name.split(":", 2)[0] : "minecraft", name.replaceFirst("^.*:", ""));
    }

    public ResourceLocation(String space, String path) {
        this.name = space + ":" + path;
    }

    public static ResourceLocation m_135822_(String name, char by) {
        return new ResourceLocation(name.replace(by, ':'));
    }

    @Override
    public String toString() {
        return name;
    }
}
