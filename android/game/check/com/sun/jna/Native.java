package com.sun.jna;

/** Stands in for JNA's class of this name, which opens libraries past Java (libraries.sh). */
public final class Native {
  private static native long open(String name, int flags);

  private static native int which(long library);

  /** The builds two libraries come from when JNA, loaded from `jna`, opens them. */
  public static String what(String jna, String mod, String other) {
    System.load(jna);
    int now = 2; // RTLD_NOW
    return which(open(mod, now)) + " " + which(open(other, now));
  }
}
