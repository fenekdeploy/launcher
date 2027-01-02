// Keeps a multi-release jar for the Javas that read it: drops everything under
// META-INF/versions/<n>/ above the Java given, in place, which no such Java ever loads.
// Other readers of the jar stumble over it: an old Fabric Loader (0.11 to 0.14) reads every
// class of every jar on the class path with its own ASM and stops at a Java 25 one before
// the game starts, and Forge's and NeoForge's jar reader (securejarhandler) on Java 17 or 21
// takes the newest module description it finds, cannot read a Java 25 one and names the jar
// by its file instead, so LWJGL's core stops being module org.lwjgl and every other LWJGL
// module fails to resolve. Java 8 API only.
//   java OlderVersions.java <max java> <jar>...
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.util.Enumeration;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import java.util.zip.ZipOutputStream;

public final class OlderVersions {
  private static final Pattern VERSIONED =
      Pattern.compile("META-INF/versions/([0-9]{1,3})/.*");

  public static void main(String[] args) throws IOException {
    int max = Integer.parseInt(args[0]);
    for (int i = 1; i < args.length; i++) {
      Path jar = Paths.get(args[i]);
      Path out = jar.resolveSibling(jar.getFileName() + ".tmp");
      int dropped = 0;
      try (ZipFile zip = new ZipFile(jar.toFile());
          ZipOutputStream to = new ZipOutputStream(Files.newOutputStream(out))) {
        Enumeration<? extends ZipEntry> entries = zip.entries();
        while (entries.hasMoreElements()) {
          ZipEntry entry = entries.nextElement();
          Matcher m = VERSIONED.matcher(entry.getName());
          if (m.matches() && Integer.parseInt(m.group(1)) > max) {
            dropped++;
            continue;
          }
          ZipEntry copy = new ZipEntry(entry.getName());
          copy.setTime(entry.getTime());
          to.putNextEntry(copy);
          try (InputStream in = zip.getInputStream(entry)) {
            copyAll(in, to);
          }
          to.closeEntry();
        }
      }
      if (dropped == 0) {
        Files.delete(out);
      } else {
        Files.move(out, jar, StandardCopyOption.REPLACE_EXISTING);
        System.out.println(jar.getFileName() + ": dropped " + dropped + " file(s) above Java " + max);
      }
    }
  }

  private static void copyAll(InputStream in, OutputStream out) throws IOException {
    byte[] buffer = new byte[65536];
    for (int n; (n = in.read(buffer)) > 0; ) out.write(buffer, 0, n);
  }
}
