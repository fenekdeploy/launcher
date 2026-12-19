// What the phone lab asks of a Java runtime before the game (stage 3):
// it starts, the JIT and threads work, files, zip and SHA-256 work, and
// the numbers the game reads are sane. Prints fixed words and numbers only. Java 8 API
// only: the same check runs on every runtime the phone gets (8, 17, 21, 25).
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.concurrent.atomic.AtomicLong;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import java.util.zip.ZipOutputStream;

public final class Check {
  public static void main(String[] args) throws Exception {
    Runtime runtime = Runtime.getRuntime();
    System.out.println("java " + System.getProperty("java.version")
        + ", " + System.getProperty("os.arch")
        + ", " + runtime.availableProcessors() + " processors"
        + ", heap up to " + runtime.maxMemory() / (1024 * 1024) + " MiB");
    if (!"aarch64".equals(System.getProperty("os.arch"))) fail("os.arch");

    // The JIT: the same loop timed cold and warm.
    long cold = loop(), warm = 0;
    for (int i = 0; i < 20; i++) warm = loop();
    System.out.println("loop " + cold / 1000 + " us cold, " + warm / 1000 + " us warm");

    // Threads on every processor.
    AtomicLong sum = new AtomicLong();
    Thread[] threads = new Thread[runtime.availableProcessors()];
    for (int i = 0; i < threads.length; i++) {
      threads[i] = new Thread(() -> sum.addAndGet(count()));
      threads[i].start();
    }
    for (Thread thread : threads) thread.join();
    if (sum.get() != (long) threads.length * count()) fail("threads");

    // Files, zip (the game's jars) and SHA-256 (the launcher's checks).
    Path dir = Files.createTempDirectory("check");
    ByteArrayOutputStream bytes = new ByteArrayOutputStream();
    try (ZipOutputStream zip = new ZipOutputStream(bytes)) {
      zip.putNextEntry(new ZipEntry("a.txt"));
      byte[] word = "launcher".getBytes("UTF-8");
      for (int i = 0; i < 1000; i++) zip.write(word);
    }
    Path file = Files.write(dir.resolve("a.zip"), bytes.toByteArray());
    try (ZipInputStream zip = new ZipInputStream(new ByteArrayInputStream(Files.readAllBytes(file)))) {
      if (zip.getNextEntry() == null || readAll(zip) != 8000) fail("zip");
    }
    StringBuilder digest = new StringBuilder();
    for (byte b : MessageDigest.getInstance("SHA-256").digest("launcher".getBytes("UTF-8"))) {
      digest.append(String.format("%02x", b & 0xff));
    }
    if (!digest.toString().startsWith("ec9a6e9f")) fail("sha256");
    Files.delete(file);
    // A folder the game opens: a runtime with
    // AndroidOpen hands "xdg-open" to the game screen, which logs "link: folder other";
    // one without it cannot start the program. Either way the check goes on.
    try {
      Process opened = new ProcessBuilder("xdg-open", dir.toUri().toString()).start();
      System.out.println("link handed over, exit " + opened.waitFor());
    } catch (java.io.IOException e) {
      System.out.println("link not handed over");
    }
    Files.delete(dir);
    System.out.println("Java works.");
  }

  private static int readAll(java.io.InputStream in) throws java.io.IOException {
    byte[] buffer = new byte[4096];
    int total = 0;
    for (int read; (read = in.read(buffer)) > 0; ) total += read;
    return total;
  }

  private static long count() {
    long n = 0;
    for (int i = 0; i < 5_000_000; i++) n += i % 7;
    return n;
  }

  private static long loop() {
    long start = System.nanoTime();
    count();
    return System.nanoTime() - start;
  }

  private static void fail(String what) {
    System.out.println("Java failed: " + what);
    System.exit(1);
  }
}
