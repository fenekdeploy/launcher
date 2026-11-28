package to.fenek.frames;

import java.io.File;
import java.lang.instrument.Instrumentation;

/**
 * {@code -javaagent:fenekskins-frames.jar=<file>}: counts the game's frame times and
 * writes them to that file. With {@code -Dfenekskins.retina=off}
 * the game's window also draws a pixel a point, without Retina or Windows' scale
 * ({@link Retina}). Anything that goes
 * wrong leaves the game as it would run without it.
 */
public final class Agent {
    private Agent() {}

    public static void premain(String args, Instrumentation instrumentation) {
        try {
            if (Retina.asked()) {
                instrumentation.addTransformer(new Retina(), false);
            }
        } catch (Throwable ignored) {
            // The window keeps Retina.
        }
        try {
            File out = Report.target(args);
            if (out == null) {
                return;
            }
            instrumentation.addTransformer(new Swap(), false);
            final Report report = new Report(instrumentation, out);
            Thread thread = new Thread(report, "launcher-frames");
            thread.setDaemon(true);
            thread.setPriority(Thread.MIN_PRIORITY);
            thread.start();
            Runtime.getRuntime().addShutdownHook(new Thread("launcher-frames-last") {
                @Override
                public void run() {
                    report.write();
                }
            });
        } catch (Throwable ignored) {
            // The game runs without the count.
        }
    }
}
