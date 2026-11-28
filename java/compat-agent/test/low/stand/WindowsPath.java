package stand;

/** Stands in for the JDK's Windows path: a file that is there or not. */
public final class WindowsPath {
    final boolean there;

    public WindowsPath(boolean there) {
        this.there = there;
    }
}
