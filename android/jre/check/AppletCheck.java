// What the phone lab asks of Java 8's AWT (stage 5): with the
// runtime's Caciocavallo (lib/cacio.jar), a Frame holds an applet with a canvas the way
// launchwrapper's tweakers for the versions before 1.6 build it, an applet added twice as
// Quilt's launcher does, and text draws. Prints fixed words and numbers only. Java 8 API
// only.
import java.applet.Applet;
import java.applet.AppletContext;
import java.applet.AppletStub;
import java.awt.BorderLayout;
import java.awt.Canvas;
import java.awt.Color;
import java.awt.Dimension;
import java.awt.EventQueue;
import java.awt.Frame;
import java.awt.Graphics;
import java.awt.Toolkit;
import java.awt.image.BufferedImage;
import java.net.URL;
import javax.swing.JPanel;

public final class AppletCheck {
  /** The game's applet: a canvas for LWJGL's Display.setParent. */
  static final class Game extends Applet {
    final Canvas canvas = new Canvas();

    @Override
    public void init() {
      setLayout(new BorderLayout());
      add(canvas, BorderLayout.CENTER);
      validate();
    }
  }

  /** launchwrapper's stand-in for the browser around the applet. */
  static final class Stub extends Applet implements AppletStub {
    @Override
    public void appletResize(int width, int height) {}

    @Override
    public boolean isActive() {
      return true;
    }

    @Override
    public URL getDocumentBase() {
      try {
        return new URL("http://www.minecraft.net/game/");
      } catch (Exception e) {
        return null;
      }
    }

    @Override
    public URL getCodeBase() {
      return getDocumentBase();
    }

    @Override
    public String getParameter(String name) {
      return null;
    }

    @Override
    public AppletContext getAppletContext() {
      return null;
    }
  }

  public static void main(String[] args) {
    watchdog();
    try {
      check();
    } catch (Throwable e) {
      // The event thread would keep a failed check alive.
      e.printStackTrace(System.out);
      Runtime.getRuntime().halt(1);
    }
  }

  private static void check() throws Exception {
    String toolkit = Toolkit.getDefaultToolkit().getClass().getName();
    System.out.println("toolkit " + toolkit);
    if (!toolkit.equals("net.java.openjdk.cacio.ctc.CTCToolkit")) fail("toolkit");

    Frame frame = new Frame();
    frame.setTitle("Minecraft");
    frame.setBackground(Color.BLACK);
    JPanel panel = new JPanel();
    frame.setLayout(new BorderLayout());
    panel.setPreferredSize(new Dimension(854, 480));
    frame.add(panel, BorderLayout.CENTER);
    frame.pack();
    frame.setLocationRelativeTo(null);
    frame.setVisible(true);
    System.out.println("frame shown");

    Game game = new Game();
    Stub stub = new Stub();
    game.setStub(stub);
    stub.setLayout(new BorderLayout());
    stub.add(game, BorderLayout.CENTER);
    stub.validate();
    frame.removeAll();
    frame.setLayout(new BorderLayout());
    frame.add(stub, BorderLayout.CENTER);
    frame.validate();
    game.init();
    game.start();
    System.out.println("canvas " + game.canvas.getWidth() + "x" + game.canvas.getHeight());
    if (!game.canvas.isDisplayable() || game.canvas.getWidth() <= 0) fail("canvas");

    // Quilt's applet launcher adds the applet to its stand-in a second time, and AWT then
    // removes the shown applet's peer while it holds the tree lock, which the event thread
    // may be waiting for: the peer must not wait for the event thread then (it hung 1.5.2
    // under Ornithe with Quilt's loader, stage 10). Here the event thread waits for
    // the lock for sure; the watchdog fails a check that hangs.
    final Object tree = frame.getTreeLock();
    synchronized (tree) {
      EventQueue.invokeLater(
          () -> {
            synchronized (tree) {
              stub.invalidate();
            }
          });
      Thread.sleep(500);
      stub.add(game, BorderLayout.CENTER);
    }
    stub.validate();
    System.out.println("applet added twice");

    BufferedImage image = new BufferedImage(64, 16, BufferedImage.TYPE_INT_RGB);
    Graphics graphics = image.getGraphics();
    graphics.drawString("Minecraft", 2, 12);
    graphics.dispose();
    System.out.println("font " + graphics.getFont().getFamily());

    frame.dispose();
    System.out.println("AWT works.");
    System.exit(0);
  }

  /** A check that hangs prints where each thread waits and fails, within the lab's time. */
  private static void watchdog() {
    Thread dog =
        new Thread(
            () -> {
              try {
                Thread.sleep(90_000);
              } catch (InterruptedException e) {
                return;
              }
              System.out.println("AWT check hangs");
              for (java.util.Map.Entry<Thread, StackTraceElement[]> entry :
                  Thread.getAllStackTraces().entrySet()) {
                System.out.println("thread " + entry.getKey().getName());
                StackTraceElement[] frames = entry.getValue();
                for (int i = 0; i < Math.min(frames.length, 12); i++) {
                  System.out.println("  at " + frames[i]);
                }
              }
              Runtime.getRuntime().halt(3);
            },
            "watchdog");
    dog.setDaemon(true);
    dog.start();
  }

  private static void fail(String what) {
    System.out.println("AWT check failed: " + what);
    System.exit(1);
  }
}
