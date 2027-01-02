// The build's fix of the engine's LWJGL for Java 8. The engine compiles LWJGL with
// JDK 25 alone (android/engine/build.sh), so a Java 8 class's call such as
// `buffer.position(n)` on a ByteBuffer is bound to ByteBuffer.position(int), which returns
// a ByteBuffer only from Java 9. Java 8 has it on Buffer alone, and the game ended with
// NoSuchMethodError "java.nio.ByteBuffer.position(I)Ljava/nio/ByteBuffer;". This binds each
// such call to Buffer's method, as `javac --release 8` does, and casts the answer back to
// the buffer's own type. Classes under META-INF/versions (Java 9 and newer) stay as they
// are. It also adds LWJGL 2's ALC10.alcGetCurrentContext(), which mods for 1.12.2 and older
// call: LWJGL 3's has the same name and answers a long, so Java's source cannot hold both.
// Nothing else in a jar changes. Prints how many calls each jar had and fails on a
// jar it cannot read.
//   java -cp asm.jar Java8Buffers.java <jar>...
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.util.Enumeration;
import java.util.Set;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import java.util.zip.ZipOutputStream;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassVisitor;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;

public final class Java8Buffers {
  // Buffer's methods that each buffer type overrides with its own return type from Java 9.
  private static final Set<String> WITH_INT = Set.of("position", "limit");
  private static final Set<String> WITHOUT = Set.of("flip", "clear", "mark", "reset", "rewind");
  private static final long MAX_ENTRY = 16L << 20;

  private static final String ALC = "org/lwjgl/openal/ALC10";
  private static final String CONTEXT = "()Lorg/lwjgl/openal/ALCcontext;";

  private static int calls;

  public static void main(String[] args) throws IOException {
    for (String arg : args) {
      calls = 0;
      Path jar = Paths.get(arg);
      Path out = Files.createTempFile(jar.toAbsolutePath().getParent(), "java8", ".jar");
      try (ZipFile zip = new ZipFile(jar.toFile());
          ZipOutputStream to = new ZipOutputStream(Files.newOutputStream(out))) {
        Enumeration<? extends ZipEntry> entries = zip.entries();
        while (entries.hasMoreElements()) {
          ZipEntry entry = entries.nextElement();
          String name = entry.getName();
          if (name.startsWith("META-INF/") && (name.endsWith(".SF") || name.endsWith(".RSA")
              || name.endsWith(".EC") || name.endsWith(".DSA"))) {
            throw new IOException(arg + " is signed (" + name + "), which this would break");
          }
          byte[] bytes;
          try (InputStream in = zip.getInputStream(entry)) {
            bytes = read(in, name);
          }
          if (name.endsWith(".class") && !name.startsWith("META-INF/")) bytes = fixed(bytes);
          ZipEntry copy = new ZipEntry(name);
          copy.setTime(entry.getTime());
          to.putNextEntry(copy);
          to.write(bytes);
          to.closeEntry();
        }
      }
      Files.move(out, jar, StandardCopyOption.REPLACE_EXISTING);
      System.out.println(jar.getFileName() + ": " + calls + " buffer calls bound for Java 8");
    }
  }

  private static byte[] read(InputStream in, String name) throws IOException {
    ByteArrayOutputStream bytes = new ByteArrayOutputStream();
    byte[] chunk = new byte[8192];
    for (int n; (n = in.read(chunk)) != -1; ) {
      bytes.write(chunk, 0, n);
      if (bytes.size() > MAX_ENTRY) throw new IOException(name + " is over 16 MiB");
    }
    return bytes.toByteArray();
  }

  private static byte[] fixed(byte[] bytes) {
    ClassReader reader = new ClassReader(bytes);
    // No frames or sizes are recomputed: the cast leaves the same type on the stack.
    ClassWriter writer = new ClassWriter(reader, 0);
    reader.accept(new ClassVisitor(Opcodes.ASM9, writer) {
      @Override
      public void visitEnd() {
        if (reader.getClassName().equals(ALC)) addCurrentContext(cv);
        super.visitEnd();
      }

      @Override
      public MethodVisitor visitMethod(
          int access, String name, String descriptor, String signature, String[] exceptions) {
        MethodVisitor method = super.visitMethod(access, name, descriptor, signature, exceptions);
        return new MethodVisitor(Opcodes.ASM9, method) {
          @Override
          public void visitMethodInsn(
              int opcode, String owner, String name, String descriptor, boolean isInterface) {
            String own = "L" + owner + ";";
            boolean buffer = opcode == Opcodes.INVOKEVIRTUAL && owner.startsWith("java/nio/")
                && owner.endsWith("Buffer") && !owner.equals("java/nio/Buffer");
            if (buffer && WITH_INT.contains(name) && descriptor.equals("(I)" + own)) {
              calls++;
              super.visitMethodInsn(opcode, "java/nio/Buffer", name, "(I)Ljava/nio/Buffer;", false);
              super.visitTypeInsn(Opcodes.CHECKCAST, owner);
            } else if (buffer && WITHOUT.contains(name) && descriptor.equals("()" + own)) {
              calls++;
              super.visitMethodInsn(opcode, "java/nio/Buffer", name, "()Ljava/nio/Buffer;", false);
              super.visitTypeInsn(Opcodes.CHECKCAST, owner);
            } else {
              super.visitMethodInsn(opcode, owner, name, descriptor, isInterface);
            }
          }
        };
      }
    }, 0);
    return writer.toByteArray();
  }

  // `currentContext` is in our LWJGL (android/engine/lwjgl-older-mods.diff).
  private static void addCurrentContext(ClassVisitor alc) {
    MethodVisitor method = alc.visitMethod(Opcodes.ACC_PUBLIC | Opcodes.ACC_STATIC,
        "alcGetCurrentContext", CONTEXT, null, null);
    method.visitCode();
    method.visitMethodInsn(Opcodes.INVOKESTATIC, ALC, "currentContext", CONTEXT, false);
    method.visitInsn(Opcodes.ARETURN);
    method.visitMaxs(1, 0);
    method.visitEnd();
  }
}
