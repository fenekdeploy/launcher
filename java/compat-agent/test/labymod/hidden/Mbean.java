package hidden;

import java.lang.management.ManagementFactory;
import javax.management.MBeanServer;
import javax.management.ObjectName;

/**
 * The bytes of a hidden class that calls an operation of a platform MBean by name, as one
 * could ask the DiagnosticCommand MBean to load a native agent.
 */
public class Mbean {
    public static void run() throws Exception {
        MBeanServer server = ManagementFactory.getPlatformMBeanServer();
        server.invoke(new ObjectName("java.lang:type=Memory"), "gc", new Object[0], new String[0]);
        System.out.println("hidden mbean ran");
    }
}
