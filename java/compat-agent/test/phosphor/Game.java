import java.lang.reflect.Method;
import net.minecraft.launchwrapper.LaunchClassLoader;
import org.spongepowered.asm.mixin.injection.ModifyVariable;
import org.spongepowered.asm.mixin.injection.Redirect;

/** Reads a mod's class the way Mixin does, by its bytes, and says what its notes hold. */
public class Game {
    public static void main(String[] args) throws Exception {
        LaunchClassLoader loader = new LaunchClassLoader(Game.class.getClassLoader());
        System.out.println("no class " + loader.getClassBytes("not.There"));
        Class<?> c = loader.made(loader.getClassBytes(args[0] + ".MixinChunk$Vanilla"));
        Method changed = c.getMethod("changed", boolean.class);
        ModifyVariable m = changed.getAnnotation(ModifyVariable.class);
        System.out.println("slice " + m.slice().from().value());
        System.out.println(
                "rest " + m.method()[0] + " " + m.at().value() + " " + m.at().ordinal() + " "
                        + m.index() + " " + m.name()[0] + " " + m.allow() + " "
                        + changed.isAnnotationPresent(Deprecated.class));
        Redirect r = c.getMethod("redirected").getAnnotation(Redirect.class);
        System.out.println("redirect " + r.slice().from().value());
    }
}
