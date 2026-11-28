package stand;

import java.io.IOException;

/**
 * Stands in for the JDK's Windows file system provider: its access check says no, as
 * Windows does for a Low process that is asked without the file's label.
 */
public final class Provider {
    private Provider() {}

    private static boolean hasDesiredAccess(WindowsPath file, int rights) throws IOException {
        String target = Links.getFinalPath(file, true);
        return target.isEmpty() && rights > 0;
    }

    public static boolean writable(WindowsPath file) throws IOException {
        return hasDesiredAccess(file, 2);
    }

    public static void main(String[] args) throws IOException {
        System.out.println("there: " + writable(new WindowsPath(true)));
        try {
            writable(new WindowsPath(false));
            System.out.println("missing: no error");
        } catch (java.nio.file.NoSuchFileException e) {
            System.out.println("missing: no such file");
        }
    }
}
