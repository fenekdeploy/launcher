package to.fenek.compat;

import java.nio.file.Files;
import java.nio.file.Paths;

/**
 * For the guard's test: gives a class's {@code System.load} calls a second, identical
 * method reference of their own, as a crafted class could.
 */
public final class Twins {
    public static void main(String[] args) throws Exception {
        ClassFile c = new ClassFile(Files.readAllBytes(Paths.get(args[0])));
        int first = c.findMethodRefs("java/lang/System", "load", "(Ljava/lang/String;)V").get(0);
        int twin = c.addMethodRef(c.addClass("java/lang/System"), "load", "(Ljava/lang/String;)V", false);
        int moved = 0;
        for (ClassFile.Method m : c.methods) {
            int at = c.codeOf(m);
            if (at >= 0) {
                moved += ClassFile.retarget(m.attributes.get(at), first, twin);
            }
        }
        if (moved == 0) {
            throw new IllegalStateException("no call moved");
        }
        Files.write(Paths.get(args[0]), c.bytes());
    }
}
