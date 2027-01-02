#!/bin/sh
# Tests the part of compat-agent.jar that keeps a phone's game below the number of memory
# pieces the system lets it have: past the limit it collects Java's garbage once, asks again
# only when the count has grown, also near the system's limit, looks again after a list it
# could not read, and does nothing below it or off a phone.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
agent="$here/../compat-agent.jar"
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS || true
fail() { echo "$1"; exit 1; }

mkdir "$t/classes"
# A list of pieces stands in for /proc/self/maps; what the game no longer uses gives its
# pieces back as Java finalizes it, like an open stream's block.
cat > "$t/Pieces.java" <<'J'
package to.fenek.compat;

import java.io.File;
import java.io.FileWriter;

public class Pieces {
    static File maps;
    static int left;

    static void write(int lines) throws Exception {
        StringBuilder text = new StringBuilder();
        for (int i = 0; i < lines; i++) {
            text.append("7000-8000 rw-p 00000000 00:00 0\n");
        }
        File part = new File(maps.getPath() + ".part");
        try (FileWriter out = new FileWriter(part)) {
            out.write(text.toString());
        }
        if (!part.renameTo(maps)) {
            throw new IllegalStateException();
        }
    }

    static class Stream {
        @Override
        protected void finalize() throws Throwable {
            write(left);
        }
    }

    public static void main(String[] a) throws Exception {
        maps = new File(a[0]);
        left = Integer.parseInt(a[2]);
        if (a.length > 3) {
            MemoryPieces.watch(maps);
            Thread.sleep(500);
        }
        write(Integer.parseInt(a[1]));
        new Stream();
        if (a.length <= 3) {
            MemoryPieces.watch(maps);
        }
        Thread.sleep(4000);
    }
}
J
javac -nowarn -XDsuppressNotes -Xlint:-removal -cp "$agent" -d "$t/classes" "$t/Pieces.java"
run() { mkdir -p "$t/$3.d"; java -cp "$agent:$t/classes" to.fenek.compat.Pieces "$t/$3.d/maps" "$1" "$2" ${4:-} > "$t/$3"; }
run 30000 3000 gave &
run 30000 29000 stays &
run 6000 5000 few &
run 52000 51000 needs &
run 52000 53000 grows &
run 30000 3000 late late &
wait
[ "$(cat "$t/gave")" = '[launcher-compat] memory pieces: 30000 to 3000' ] \
  || fail 'a game past the limit did not collect once'
[ "$(cat "$t/stays")" = '[launcher-compat] memory pieces: 30000 to 29000' ] \
  || fail 'a game whose pieces stay did not collect once'
[ "$(cat "$t/needs")" = '[launcher-compat] memory pieces: 52000 to 51000' ] \
  || fail 'a game that needs its many pieces was stopped over and over'
[ "$(cat "$t/grows")" = '[launcher-compat] memory pieces: 52000 to 53000' ] \
  || fail 'a game that grew while Java collected was stopped again at once'
[ "$(cat "$t/late")" = '[launcher-compat] memory pieces: 30000 to 3000' ] \
  || fail 'a list that could not be read once ended the watch'
[ ! -s "$t/few" ] && [ "$(wc -l < "$t/few.d/maps")" -eq 6000 ] || fail 'a game below the limit collected'

# Where it asks again: always past what was left, the sooner the nearer the limit.
cat > "$t/After.java" <<'J'
package to.fenek.compat;

public class After {
    public static void main(String[] a) {
        for (int left = 0; left < 70_000; left += 100) {
            int next = MemoryPieces.after(left);
            if (next < MemoryPieces.MANY || next <= left || left < 60_000 && next > 63_000) {
                throw new IllegalStateException(left + " " + next);
            }
        }
        for (String home : new String[] {"/data/user/0/x/java", "/mnt/expand/1-2/user/0/x/java"}) {
            if (!MemoryPieces.appFolder(home)) {
                throw new IllegalStateException(home);
            }
        }
        if (MemoryPieces.appFolder("/usr/lib/jvm") || MemoryPieces.appFolder("")) {
            throw new IllegalStateException();
        }
    }
}
J
javac -cp "$agent" -d "$t/classes" "$t/After.java"
java -cp "$agent:$t/classes" to.fenek.compat.After || fail 'where it asks again is wrong'

# Off a phone the agent starts no such thread, also where only the variable is set.
printf 'public class Game { public static void main(String[] a) { for (Thread t : Thread.getAllStackTraces().keySet()) { if (t.getName().equals("launcher-memory-pieces")) { System.out.println("watched"); } } System.out.println("played"); } }' > "$t/Game.java"
javac -d "$t/classes" "$t/Game.java"
echo '{}' > "$t/servers"
ANDROID_ROOT=/system java "-javaagent:$agent=servers=$t/servers" -cp "$t/classes" Game > "$t/out"
grep -qx played "$t/out" || fail 'the game did not run'
! grep -q watched "$t/out" || fail 'a computer counts its pieces'
echo 'memory pieces: all checks passed'
