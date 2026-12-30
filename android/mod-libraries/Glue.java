import de.fabmax.webidl.generator.jni.nat.JniNativeGenerator;
import de.fabmax.webidl.parser.WebIdlParser;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import kotlin.coroutines.EmptyCoroutineContext;
import kotlinx.coroutines.BuildersKt;

/** Writes the C++ glue between Java and PhysX as physx-jni's own build does. */
class Glue {
  public static void main(String[] a) throws Exception {
    // parseDirectory reads the files in the disk's order, which changes the library's bytes.
    var parser = new WebIdlParser("PhysXJni", true);
    try (var files = Files.walk(Path.of(a[0]))) {
      for (var file : files.filter(f -> f.toString().endsWith(".idl")).sorted().toList()) {
        try (var in = Files.newInputStream(file)) {
          BuildersKt.runBlocking(
              EmptyCoroutineContext.INSTANCE,
              (scope, next) -> parser.parseStream(in, file.getFileName().toString(), next));
        }
      }
    }
    var gen = new JniNativeGenerator();
    gen.setPlatform(a[2]);
    gen.setPackagePrefix("physx");
    gen.setOutputDirectory(a[1]);
    gen.setGlueFileName("PhysXJniGlue.h");
    gen.generate(parser.finish());
  }
}
