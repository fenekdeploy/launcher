/** Loads two libraries as a mod does and says which builds answered (libraries.sh). */
final class LibrariesCheck {
  static native int first();

  static final class Second {
    static native int second();

    static void load(String library) {
      System.load(library);
    }
  }

  static String what(String mod, String other, String jna) throws Exception {
    System.load(mod);
    int first = first();
    // The other library gives the same functions, so it needs a class loader of its own.
    java.net.URL here = new java.io.File(System.getProperty("java.class.path")).toURI().toURL();
    ClassLoader apart = new java.net.URLClassLoader(new java.net.URL[] {here}, null);
    Class<?> second = apart.loadClass("LibrariesCheck$Second");
    java.lang.reflect.Method load = second.getDeclaredMethod("load", String.class);
    load.setAccessible(true);
    load.invoke(null, other);
    java.lang.reflect.Method ask = second.getDeclaredMethod("second");
    ask.setAccessible(true);
    return first + " " + ask.invoke(null) + ", by JNA "
        + com.sun.jna.Native.what(jna, mod, other);
  }
}
