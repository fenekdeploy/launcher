package stand;

import java.io.IOException;
import java.nio.file.NoSuchFileException;

/** Stands in for the JDK's link support: a missing file throws. */
final class Links {
    private Links() {}

    static String getFinalPath(WindowsPath file, boolean follow) throws IOException {
        if (!file.there) {
            throw new NoSuchFileException("file");
        }
        return "file";
    }
}
