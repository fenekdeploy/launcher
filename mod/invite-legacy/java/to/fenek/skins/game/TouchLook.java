package to.fenek.skins.game;

import to.fenek.skins.touch.Cover;
import to.fenek.skins.touch.Touch;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.Arrays;
import java.util.List;
import java.util.function.Predicate;
import java.util.function.Supplier;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiScreen;
import net.minecraft.client.gui.inventory.GuiContainer;
import net.minecraft.entity.EntityLivingBase;
import net.minecraft.entity.player.EntityPlayer;
import net.minecraft.inventory.Slot;

/**
 * What the phone's touch controls ask ({@link Touch.Look}) for 1.7.10 to 1.13.2, whose game
 * layers name the same things in two or three ways: the player is found by the field's type
 * and a slot's place by where a slot made with known numbers keeps it.
 */
final class TouchLook implements Touch.Look {
    private final Supplier<Minecraft> client;
    private final Predicate<EntityPlayer> flies;
    private final Predicate<EntityPlayer> rides;
    private Field player;
    /** A slot's x and y in the container's picture. */
    private Field[] place;

    TouchLook(Supplier<Minecraft> client, Predicate<EntityPlayer> flies, Predicate<EntityPlayer> rides) {
        this.client = client;
        this.flies = flies;
        this.rides = rides;
    }

    @Override
    public boolean water() {
        EntityPlayer p = player();
        return p != null && p.isInWater();
    }

    @Override
    public boolean flying() {
        EntityPlayer p = player();
        return p != null && flies.test(p);
    }

    @Override
    public boolean riding() {
        EntityPlayer p = player();
        return p != null && rides.test(p);
    }

    @Override
    public boolean mob() {
        return client.get().pointedEntity instanceof EntityLivingBase;
    }

    @Override
    public Object screen() {
        return client.get().currentScreen;
    }

    @Override
    public void parts(Object screen, List<Cover.Part> into) {
        try {
            InviteMenu.parts((GuiScreen) screen, into);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    @Override
    public Object container() {
        GuiScreen screen = client.get().currentScreen;
        return screen instanceof GuiContainer ? screen : null;
    }

    @Override
    public Class<?> containerClass() {
        return GuiContainer.class;
    }

    @Override
    public int[] gui() {
        GuiScreen screen = client.get().currentScreen;
        return screen == null ? null : new int[] {screen.width, screen.height};
    }

    @Override
    public int[] slots(Object container) {
        try {
            if (place == null) {
                place = place();
            }
            List<?> slots = ((GuiContainer) container).inventorySlots.inventorySlots;
            int[] out = new int[slots.size() * 2];
            int n = 0;
            for (Object slot : slots) {
                out[n++] = place[0].getInt(slot);
                out[n++] = place[1].getInt(slot);
            }
            return Arrays.copyOf(out, n);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    private EntityPlayer player() {
        try {
            if (player == null) {
                Field found = null;
                for (Field field : Minecraft.class.getDeclaredFields()) {
                    if (EntityPlayer.class.isAssignableFrom(field.getType()) && !Modifier.isStatic(field.getModifiers())) {
                        if (found != null) {
                            throw new IllegalStateException("two players");
                        }
                        found = field;
                    }
                }
                if (found == null) {
                    throw new IllegalStateException("no player");
                }
                found.setAccessible(true);
                player = found;
            }
            return (EntityPlayer) player.get(client.get());
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        }
    }

    private static Field[] place() throws ReflectiveOperationException {
        Slot probe = new Slot(null, 0, 1013, 1019);
        Field[] found = new Field[2];
        for (Field field : Slot.class.getDeclaredFields()) {
            if (Modifier.isStatic(field.getModifiers()) || field.getType() != int.class) {
                continue;
            }
            field.setAccessible(true);
            int value = field.getInt(probe);
            if (value == 1013) {
                found[0] = field;
            } else if (value == 1019) {
                found[1] = field;
            }
        }
        if (found[0] == null || found[1] == null) {
            throw new NoSuchFieldException("a slot's place");
        }
        return found;
    }
}
