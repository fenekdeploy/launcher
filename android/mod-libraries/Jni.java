import com.badlogic.gdx.jnigen.NativeCodeGenerator;

/** Writes the C++ of the JNI methods that imgui-java keeps in its Java sources. */
class Jni {
  public static void main(String[] a) throws Exception {
    new NativeCodeGenerator().generate(a[0], a[1], a[2]);
  }
}
