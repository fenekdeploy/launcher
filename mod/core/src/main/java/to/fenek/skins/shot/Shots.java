package to.fenek.skins.shot;

import to.fenek.skins.invite.Invite;
import to.fenek.skins.texts.Words;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.StandardOpenOption;
import java.security.SecureRandom;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.regex.Pattern;

/**
 * [Copy] and [To a friend] at the end of the game's "Saved screenshot" line ("Screenshot to a friend",
 * stage 4). The game's hooks call in here: {@link #buttons} when the line comes to the chat,
 * {@link #click} when the player clicks a word in it. A click is written to {@code shot.json}
 * in the launcher's exchange folder ({@code -Dfenekskins.share}); the launcher copies the
 * shot, or brings up its friends list, and answers in {@code shot-done.json}, which turns into
 * a grey line under it. Off with no exchange folder, or when the game's click hook is not in.
 *
 * <p>Only the file's name goes to the launcher, which looks for it in this installation's
 * screenshots folder only. The words carry a random number, not the name: a server that
 * writes its own line into the chat cannot make one that works.
 */
public final class Shots {
    /** The click hook is in, as a system property: the one store every class loader shares. */
    static final String HOOKED = "fenekskins.shot.hooked";
    static final String SHOT = "shot.json";
    static final String DONE = "shot-done.json";
    /** The game's screenshot line: the translation key of "Saved screenshot as …". */
    public static final String KEY = "screenshot.success";
    /** How long the launcher has to answer a click. */
    static final long WAIT_MS = 30_000;
    static final long POLL_MS = 250;
    /** A line is for a shot the game wrote just now; an older file is not offered. */
    static final long FRESH_MS = 120_000;
    /** The words of this many recent lines still work. */
    static final int KEPT = 32;
    static final int MAX_FILE = 4096;
    /** The names the game gives a shot: 2026-11-08_06.40.12.png, with _1 and on for a second one. */
    static final Pattern NAME = Pattern.compile("[0-9A-Za-z][0-9A-Za-z_.-]{0,95}\\.png");
    private static final int FIRST_ID = 1 << 30;
    private static final String MESSAGE = "Fenek Skins: ";

    /** How the game's layer puts a grey line of this text into the chat, from any thread. */
    public interface Chat {
        void say(String text);
    }

    private static final SecureRandom RANDOM = new SecureRandom();
    /** The number on a word → what it asks for; the newest {@link #KEPT} lines' words. */
    private static final Map<Integer, Ask> ASKS = new LinkedHashMap<Integer, Ask>() {
        private static final long serialVersionUID = 1L;

        @Override
        protected boolean removeEldestEntry(Map.Entry<Integer, Ask> eldest) {
            return size() > KEPT * 2;
        }
    };
    private static long seq;

    static final class Ask {
        final String act;
        /** The shot's name; null for an act about no file. */
        final String file;
        final String lang;

        Ask(String act, String file, String lang) {
            this.act = act;
            this.file = file;
            this.lang = lang;
        }
    }

    private Shots() {}

    /** The game's click hook is in: from now on the line gets its words. */
    public static void hooked() {
        System.setProperty(HOOKED, "true");
    }

    static boolean isHooked() {
        return "true".equals(System.getProperty(HOOKED));
    }

    /** A word to add after the screenshot line: its text with the brackets, its hint, its page number. */
    public static final class Word {
        public final String text;
        public final String hint;
        public final int page;

        Word(String text, String hint, int page) {
            this.text = text;
            this.hint = hint;
            this.page = page;
        }
    }

    /**
     * The two words to add after the game's screenshot line, [Copy] and [To a friend]; null
     * when the line gets none. {@code name} is the file name the line shows, {@code path} the
     * file its click opens and {@code lang} the game's language ({@code xx_xx}). The game's
     * layer draws them green, with the hint on hover and a click that turns a book's page to
     * {@link Word#page}, which no chat does anything with.
     */
    public static Word[] words(String name, String path, String lang) {
        try {
            if (!isHooked() || folder() == null || !shot(name, path, System.currentTimeMillis())) {
                return null;
            }
            Text text = Text.of(lang);
            return new Word[] {
                new Word("[" + text.copy + "]", text.copyHint, remember(new Ask("copy", name, lang))),
                new Word("[" + text.friend + "]", text.friendHint, remember(new Ask("friend", name, lang)))
            };
        } catch (RuntimeException e) {
            System.err.println(MESSAGE + "no words for the shot (" + e.getClass().getSimpleName() + ")");
            return null;
        }
    }

    /**
     * The player clicked a word whose click event turns a book's page ({@code page}, the
     * event's value): true when it is one of these words, and the game is to do nothing more
     * with it. The answer comes later through {@code chat}.
     */
    public static boolean click(String page, Chat chat) {
        Ask ask = ask(page);
        if (ask == null) {
            return false;
        }
        send(ask, chat);
        return true;
    }

    /**
     * "Invite friends" pressed in one of the game's menus ({@link to.fenek.skins.invite.Menu}):
     * the same exchange, about no file. {@code chat} hears only of a press that did not work.
     */
    public static void invite(String lang, Chat chat) {
        send(new Ask("invite", null, lang), chat);
    }

    private static void send(Ask ask, Chat chat) {
        try {
            Path folder = folder();
            long mine = folder == null ? -1 : write(folder, ask, System.currentTimeMillis());
            if (mine < 0) {
                chat.say(Text.of(ask.lang).failed);
            } else {
                follow(folder, mine, ask, chat, WAIT_MS, POLL_MS);
            }
        } catch (RuntimeException e) {
            System.err.println(MESSAGE + "the shot click failed (" + e.getClass().getSimpleName() + ")");
        }
    }

    /** Whether this number is on one of the recent words: a page number that is ours. */
    static Ask ask(String page) {
        if (page == null || page.length() > 10) {
            return null;
        }
        int id;
        try {
            id = Integer.parseInt(page.trim());
        } catch (NumberFormatException e) {
            return null;
        }
        synchronized (ASKS) {
            return ASKS.get(id);
        }
    }

    /** The launcher's exchange folder, or null. */
    static Path folder() {
        return Invite.folder(System.getProperty(Invite.PROPERTY));
    }

    /**
     * Whether the line is about a shot the game wrote just now: a file name the game gives, the
     * same name at the end of the path, in a folder named screenshots, written in the last
     * {@link #FRESH_MS}.
     */
    static boolean shot(String name, String path, long now) {
        if (name == null || path == null || !NAME.matcher(name).matches() || path.length() > 4096
                || path.indexOf('\0') >= 0) {
            return false;
        }
        File file = new File(path);
        File parent = file.getParentFile();
        if (!file.isAbsolute() || !name.equals(file.getName()) || parent == null
                || !"screenshots".equals(parent.getName())) {
            return false;
        }
        try {
            Path real = Invite.path(path);
            if (!Files.isRegularFile(real, LinkOption.NOFOLLOW_LINKS)) {
                return false;
            }
            long modified = Files.getLastModifiedTime(real, LinkOption.NOFOLLOW_LINKS).toMillis();
            return Math.abs(now - modified) <= FRESH_MS;
        } catch (IOException | RuntimeException e) {
            return false;
        }
    }

    private static int remember(Ask ask) {
        synchronized (ASKS) {
            int id;
            do {
                id = FIRST_ID + RANDOM.nextInt(Integer.MAX_VALUE - FIRST_ID);
            } while (ASKS.containsKey(id));
            ASKS.put(id, ask);
            return id;
        }
    }

    /** shot.json for this click, written to a part file and moved over the old one; its seq, or -1. */
    static synchronized long write(Path folder, Ask ask, long now) {
        if (seq == 0) {
            seq = Math.max(seqOf(read(folder.resolve(SHOT))), seqOf(read(folder.resolve(DONE))));
        }
        long mine = ++seq;
        JsonObject shot = new JsonObject();
        shot.addProperty("seq", mine);
        shot.addProperty("act", ask.act);
        if (ask.file != null) {
            shot.addProperty("file", ask.file);
        }
        shot.addProperty("at", now);
        Path target = folder.resolve(SHOT);
        Path part = folder.resolve(SHOT + ".tmp");
        try {
            Files.deleteIfExists(part);
            try (OutputStream out = Files.newOutputStream(part, StandardOpenOption.CREATE_NEW,
                    StandardOpenOption.WRITE, LinkOption.NOFOLLOW_LINKS)) {
                out.write(shot.toString().getBytes(StandardCharsets.UTF_8));
            }
            try {
                Files.move(part, target, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
            } catch (AtomicMoveNotSupportedException e) {
                Files.move(part, target, StandardCopyOption.REPLACE_EXISTING);
            }
            return mine;
        } catch (IOException e) {
            return -1;
        }
    }

    /**
     * A thread of its own follows shot-done.json for this seq, and says how it went; nothing
     * when a newer click took its place, whose own thread tells.
     */
    static void follow(final Path folder, final long mine, final Ask ask, final Chat chat, final long waitMs,
            final long pollMs) {
        Thread thread = new Thread(new Runnable() {
            @Override
            public void run() {
                Answer answer = answer(folder, mine, waitMs, pollMs);
                Text text = Text.of(ask.lang);
                if (answer == Answer.SILENT) {
                    chat.say(text.silent);
                } else if (answer == Answer.FAILED) {
                    chat.say(text.failed);
                } else if (answer == Answer.OK && "copy".equals(ask.act)) {
                    chat.say(text.copied);
                }
            }
        }, "Fenek Skins shot");
        thread.setDaemon(true);
        thread.start();
    }

    /** A newer click lies in shot.json: the launcher may never have seen this one. */
    static boolean passed(Path folder, long mine) {
        return seqOf(read(folder.resolve(SHOT))) > mine;
    }

    /** How the launcher answered a click. */
    enum Answer {
        OK,
        FAILED,
        /** No answer in time. */
        SILENT,
        /** A newer click took its place: its own thread tells. */
        PASSED
    }

    /**
     * The launcher's answer to this seq. Whether a newer click took its place is read once
     * per round and kept, so a failed later read never turns a passed click into silence.
     */
    static Answer answer(Path folder, long mine, long waitMs, long pollMs) {
        long end = System.currentTimeMillis() + waitMs;
        while (true) {
            Boolean ok = done(read(folder.resolve(DONE)), mine);
            if (ok != null) {
                return ok ? Answer.OK : Answer.FAILED;
            }
            if (passed(folder, mine)) {
                return Answer.PASSED;
            }
            if (System.currentTimeMillis() >= end) {
                return Answer.SILENT;
            }
            try {
                Thread.sleep(pollMs);
            } catch (InterruptedException e) {
                return Answer.PASSED;
            }
        }
    }

    /** shot-done.json's ok when it answers this seq; null otherwise or for anything else in it. */
    static Boolean done(byte[] raw, long mine) {
        JsonObject done = object(raw);
        if (done == null || !number(done.get("seq")) || done.get("seq").getAsLong() != mine) {
            return null;
        }
        JsonElement ok = done.get("ok");
        if (ok == null || !ok.isJsonPrimitive() || !ok.getAsJsonPrimitive().isBoolean()) {
            return null;
        }
        return ok.getAsBoolean();
    }

    static long seqOf(byte[] raw) {
        JsonObject object = object(raw);
        if (object == null || !number(object.get("seq"))) {
            return 0;
        }
        long value = object.get("seq").getAsLong();
        return value > 0 && value < Long.MAX_VALUE / 2 ? value : 0;
    }

    private static boolean number(JsonElement element) {
        return element != null && element.isJsonPrimitive() && element.getAsJsonPrimitive().isNumber();
    }

    private static JsonObject object(byte[] raw) {
        if (raw == null) {
            return null;
        }
        try {
            JsonElement element = new JsonParser().parse(new String(raw, StandardCharsets.UTF_8));
            return element.isJsonObject() ? element.getAsJsonObject() : null;
        } catch (RuntimeException e) {
            return null;
        }
    }

    /** A file of at most {@link #MAX_FILE} bytes, never through a link; null otherwise. */
    static byte[] read(Path path) {
        if (!Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)) {
            return null;
        }
        try (InputStream in = Files.newInputStream(path, LinkOption.NOFOLLOW_LINKS)) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[1024];
            int n;
            while ((n = in.read(buffer)) > 0) {
                out.write(buffer, 0, n);
                if (out.size() > MAX_FILE) {
                    return null;
                }
            }
            return out.toByteArray();
        } catch (IOException e) {
            return null;
        }
    }

    /** The words of the line under a screenshot. */
    static final class Text {
        final String copy;
        final String copyHint;
        final String friend;
        final String friendHint;
        final String copied;
        final String failed;
        final String silent;

        private Text(String copy, String copyHint, String friend, String friendHint, String copied, String failed,
                String silent) {
            this.copy = copy;
            this.copyHint = copyHint;
            this.friend = friend;
            this.friendHint = friendHint;
            this.copied = copied;
            this.failed = failed;
            this.silent = silent;
        }

        /** The words in the game's language ({@link Words}). */
        static Text of(String lang) {
            return new Text(Words.get(lang, "shot.copy"), Words.get(lang, "shot.copyHint"),
                    Words.get(lang, "shot.friend"), Words.get(lang, "shot.friendHint"),
                    Words.get(lang, "shot.copied"), Words.get(lang, "shot.failed"), Words.get(lang, "shot.silent"));
        }
    }

    /** For the tests: the word numbers are forgotten and seq starts again from the files. */
    static void reset() {
        synchronized (ASKS) {
            ASKS.clear();
        }
        synchronized (Shots.class) {
            seq = 0;
        }
    }
}
