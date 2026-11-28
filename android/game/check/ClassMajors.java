// The build's check that a jar's classes load on an older Java: every class
// outside META-INF/versions is at most the class file version given. Prints the first one
// that is newer and fails; Java 8 API only.
//   java ClassMajors.java <max major> <jar>...
import java.io.DataInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.Enumeration;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

public final class ClassMajors {
  public static void main(String[] args) throws IOException {
    int max = Integer.parseInt(args[0]);
    for (int i = 1; i < args.length; i++) {
      try (ZipFile zip = new ZipFile(args[i])) {
        Enumeration<? extends ZipEntry> entries = zip.entries();
        while (entries.hasMoreElements()) {
          ZipEntry entry = entries.nextElement();
          String name = entry.getName();
          if (!name.endsWith(".class") || name.startsWith("META-INF/")) continue;
          try (InputStream in = zip.getInputStream(entry)) {
            DataInputStream data = new DataInputStream(in);
            if (data.readInt() != 0xCAFEBABE) throw new IOException(name + " is not a class");
            data.readUnsignedShort();
            int major = data.readUnsignedShort();
            if (major > max) {
              System.err.println(args[i] + ": " + name + " is class file " + major + ", above " + max);
              System.exit(1);
            }
          }
        }
      }
    }
  }
}
