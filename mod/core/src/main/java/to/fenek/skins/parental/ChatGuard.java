package to.fenek.skins.parental;

import to.fenek.skins.probe.Probe;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.text.Normalizer;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * The safe chat of the parental control: with
 * {@code -Dfenekskins.chatguard=<instance>/runs/<run id>/chat-guard}, which the launcher
 * passes when the parent turned it on, each chat line from a server passes through
 * {@link #check}: swear words become stars, links become "[link hidden]", and a line that
 * looks like a scam is replaced as a whole by "Hidden: looks like a scam". The lists come from
 * the launcher (the signed kind {@code chat-guard}); nothing is sent anywhere.
 *
 * <p>No regular expressions: the line is cut into words, each word is folded (lower case,
 * look-alike Latin letters and digits read in both alphabets, letters spaced out
 * one by one joined again) and compared with the lists. Our worlds' 22-character codes are
 * never touched; a chunk of that shape that does not read as random (a word padded out to
 * the length, a swear word inside) is read like any other. The game's layers pass only what players and servers wrote, never the
 * game's own messages.
 */
public final class ChatGuard {
    public static final String PROPERTY = "fenekskins.chatguard";
    static final String FILE = "chat-guard";
    static final int MAX_FILE = 256 * 1024;
    static final int MAX_ENTRIES = 8_000;
    static final int MAX_ENTRY = 64;
    /** Longer lines keep their first part only, checked: the rest is never shown. */
    static final int MAX_LINE = 4_096;
    /** Our worlds' invite codes: 22 of these characters. */
    static final int CODE_LENGTH = 22;
    /** Different characters a code has at least: a random one has about 18. */
    static final int CODE_DISTINCT = 12;

    /** What became of a line. */
    public enum Kind {
        KEPT,
        CHANGED,
        HIDDEN
    }

    /** A checked line. */
    public static final class Result {
        public final Kind kind;
        public final String text;

        Result(Kind kind, String text) {
            this.kind = kind;
            this.text = text;
        }
    }

    /** The lists, folded the same way as the words they are compared with. */
    static final class Lists {
        final List<String> roots;
        final Set<String> words;
        final List<String> allow;
        final List<String> scam;
        final Set<String> tlds;

        Lists(List<String> roots, Set<String> words, List<String> allow, List<String> scam, Set<String> tlds) {
            this.roots = roots;
            this.words = words;
            this.allow = allow;
            this.scam = scam;
            this.tlds = tlds;
        }
    }

    private static volatile Lists lists;
    private static volatile boolean loaded;

    /**
     * The game's translation keys of a line someone wrote: their words are the key's last
     * argument. Every other key is the game's own text and is never changed.
     */
    private static final Set<String> CHAT_KEYS = new HashSet<String>(Arrays.asList(
            "chat.type.text", "chat.type.emote", "chat.type.announcement", "chat.type.team.text",
            "chat.type.team.sent", "commands.message.display.incoming", "commands.message.display.outgoing"));

    private ChatGuard() {}

    /** Whether a line with this translation key is one someone wrote. */
    public static boolean chatKey(String key) {
        return key != null && CHAT_KEYS.contains(key);
    }

    /** Whether the safe chat is on in this game. */
    public static boolean on() {
        return lists() != null;
    }

    private static Lists lists() {
        if (!loaded) {
            synchronized (ChatGuard.class) {
                if (!loaded) {
                    lists = load();
                    loaded = true;
                }
            }
        }
        return lists;
    }

    private static Lists load() {
        String value = System.getProperty(PROPERTY);
        if (value == null || value.isEmpty()) {
            return null;
        }
        return orEmpty(read(value));
    }

    /**
     * The launcher asked for the safe chat, so it stays on even when its file cannot be read:
     * with no lists, links and lines that open a web page are still hidden.
     */
    static Lists orEmpty(Lists read) {
        if (read != null) {
            return read;
        }
        List<String> none = Collections.emptyList();
        return new Lists(none, Collections.<String>emptySet(), none, none, Collections.<String>emptySet());
    }

    private static Lists read(String value) {
        try {
            Path file = Probe.runFile(value, FILE);
            if (file == null || !Files.isRegularFile(file, LinkOption.NOFOLLOW_LINKS) || Files.size(file) > MAX_FILE) {
                return null;
            }
            return parse(new String(Files.readAllBytes(file), StandardCharsets.UTF_8));
        } catch (IOException | RuntimeException e) {
            return null;
        }
    }

    /** The lists of the launcher's file, or {@code null} when it is not one. */
    static Lists parse(String text) {
        try {
            JsonElement root = new JsonParser().parse(text);
            if (!root.isJsonObject()) {
                return null;
            }
            JsonObject object = root.getAsJsonObject();
            int[] budget = {MAX_ENTRIES};
            List<String> roots = entries(object, "roots", budget, false);
            List<String> words = entries(object, "words", budget, false);
            List<String> allow = entries(object, "allow", budget, false);
            List<String> scam = entries(object, "scam", budget, true);
            List<String> tlds = entries(object, "tlds", budget, false);
            if (roots == null || words == null || allow == null || scam == null || tlds == null) {
                return null;
            }
            return new Lists(roots, new HashSet<String>(words), allow, scam, new HashSet<String>(tlds));
        } catch (RuntimeException e) {
            return null;
        }
    }

    private static List<String> entries(JsonObject object, String name, int[] budget, boolean phrase) {
        JsonElement value = object.get(name);
        if (value == null) {
            return Collections.emptyList();
        }
        if (!value.isJsonArray()) {
            return null;
        }
        JsonArray array = value.getAsJsonArray();
        List<String> out = new ArrayList<String>();
        for (JsonElement item : array) {
            if (--budget[0] < 0 || !item.isJsonPrimitive() || !item.getAsJsonPrimitive().isString()) {
                return null;
            }
            String text = item.getAsString();
            if (text.isEmpty() || text.length() > MAX_ENTRY) {
                return null;
            }
            if (phrase) {
                String folded = phrase(text, false);
                String cyr = phrase(text, true);
                if (!folded.trim().isEmpty()) {
                    out.add(folded);
                }
                if (!cyr.equals(folded) && !cyr.trim().isEmpty()) {
                    out.add(cyr);
                }
            } else {
                String word = text.toLowerCase(Locale.ROOT).replace('\u0451', '\u0435');
                out.add(word);
                // An allowed word is known in each form a word is folded to.
                String cyr = fold(word, true);
                if (name.equals("allow") && !cyr.equals(word)) {
                    out.add(cyr);
                }
            }
        }
        return out;
    }

    /** The stronger of two answers on one line: hidden over changed over kept. */
    public static Result stronger(Result a, Result b) {
        return b.kind.ordinal() > a.kind.ordinal() ? b : a;
    }

    /** Checks a line a player or a server wrote, in the game's language for the words put in. */
    public static Result check(String line, String language) {
        Lists l = lists();
        if (l == null || line == null || line.isEmpty()) {
            return new Result(Kind.KEPT, line);
        }
        return check(l, line, language);
    }

    static Result check(Lists l, String line, String language) {
        // Read as it shows: a character that draws nothing, or a colour code, never splits a word,
        // and a letter or space drawn another way (wide, styled, a blank of another kind) is read
        // as the plain one.
        Result seen = checkVisible(l, View.of(line), language);
        // A blank filler takes the room of a space: words that stand apart by it are read apart too.
        String spaced = spaced(line);
        if (!spaced.equals(line)) {
            seen = stronger(seen, checkVisible(l, View.of(spaced), language));
        }
        if (seen.kind != Kind.KEPT) {
            return seen;
        }
        // A line past the limit is never kept as it came, even when what shows of it fits.
        if (line.length() > MAX_LINE) {
            return new Result(Kind.CHANGED, seen.text);
        }
        // Read above in the order it was written: a sign that would draw it turned around goes.
        return turned(line) ? new Result(Kind.CHANGED, drawn(line)) : new Result(Kind.KEPT, line);
    }

    /** Whether this is one of the blank fillers that letters are drawn without. */
    private static boolean filler(int c) {
        return c == 0x115F || c == 0x1160 || c == 0x3164 || c == 0xFFA0;
    }

    /** The line with a space for each filler. */
    private static String spaced(String line) {
        StringBuilder out = null;
        for (int k = 0; k < line.length(); k++) {
            if (filler(line.charAt(k))) {
                if (out == null) {
                    out = new StringBuilder(line);
                }
                out.setCharAt(k, ' ');
            }
        }
        return out == null ? line : out.toString();
    }

    /** The signs that open and close a stretch drawn in a direction of its own. */
    private static boolean turns(char c) {
        return (c >= '\u202a' && c <= '\u202e') || (c >= '\u2066' && c <= '\u2069');
    }

    private static boolean turned(String line) {
        for (int k = 0; k < line.length(); k++) {
            if (turns(line.charAt(k))) {
                return true;
            }
        }
        return false;
    }

    /**
     * A piece of a line as it came, for a line put together anew: without colour codes and
     * characters that draw nothing, but with the marks its letters need and the joiners of
     * some scripts and of emoji.
     */
    private static String drawn(String part) {
        String read = piece(part);
        StringBuilder out = new StringBuilder(read.length());
        for (int k = 0; k < read.length();) {
            int c = read.codePointAt(k);
            if (Character.getType(c) != Character.FORMAT || c == 0x200C || c == 0x200D) {
                out.appendCodePoint(c);
            }
            k += Character.charCount(c);
        }
        return out.toString();
    }

    /** A line as it is read, and where in the line as it came each of its characters stands. */
    private static final class View {
        final String text;
        private final String line;
        /** One more than the text has characters; {@code null} when they cannot be matched. */
        private final int[] at;

        private View(String text, String line, int[] at) {
            this.text = text;
            this.line = line;
            this.at = at;
        }

        static View of(String line) {
            String text = plain(visible(line));
            if (line.length() > MAX_LINE) {
                return new View(text, line, null);
            }
            StringBuilder read = new StringBuilder(text.length());
            int[] at = new int[text.length() + 1];
            int n = line.length();
            for (int k = 0; k < n;) {
                int c = line.codePointAt(k);
                int next = k + Character.charCount(c);
                if (c == '\u00a7' && next < n) {
                    next += Character.charCount(line.codePointAt(next));
                }
                String one = plain(visible(line.substring(k, next)));
                if (read.length() + one.length() > text.length()) {
                    return new View(text, line, null);
                }
                for (int i = 0; i < one.length(); i++) {
                    at[read.length() + i] = i == 0 ? k : next;
                }
                read.append(one);
                k = next;
            }
            at[text.length()] = n;
            // Letters that join into one only next to each other: the line is then given as read.
            return new View(text, line, read.toString().equals(text) ? at : null);
        }

        /** The first {@code end} characters. */
        View head(int end) {
            return new View(text.substring(0, end), line, at == null ? null : Arrays.copyOf(at, end + 1));
        }

        /** These characters as they came. */
        String kept(int from, int to) {
            return at == null || from == to ? text.substring(from, to) : drawn(line.substring(at[from], at[to]));
        }
    }

    /**
     * The line without what draws nothing: a section sign with the code after it, format
     * characters (zero-width spaces and joiners, soft hyphens, marks of direction), marks drawn
     * on or around the letter before (variation selectors, accents), and the blank fillers that
     * letters are drawn without.
     */
    public static String visible(String line) {
        return visible(line, true);
    }

    /**
     * {@link #visible(String)}, or with {@code codes} false a section sign alone: for text made
     * of pieces that cannot be told apart, where a sign may end one piece and never takes the
     * next one's letter.
     */
    public static String visible(String line, boolean codes) {
        StringBuilder out = null;
        int n = line.length();
        int k = 0;
        while (k < n) {
            int c = line.codePointAt(k);
            int next = k + Character.charCount(c);
            boolean drop;
            if (c == '\u00a7') {
                drop = true;
                if (codes && next < n) {
                    next += Character.charCount(line.codePointAt(next));
                }
            } else {
                int type = Character.getType(c);
                drop = type == Character.FORMAT || type == Character.NON_SPACING_MARK
                    || type == Character.ENCLOSING_MARK || filler(c);
            }
            if (drop && out == null) {
                out = new StringBuilder(n);
                out.append(line, 0, k);
            } else if (!drop && out != null) {
                out.append(line, k, next);
            }
            k = next;
        }
        return out == null ? line : out.toString();
    }

    /**
     * A piece of a line without its section signs and the codes after them, which the game reads
     * within the piece; every other character stays for {@link #check}.
     */
    public static String piece(String text) {
        return piece(text, true);
    }

    /**
     * {@link #piece(String)} as the games before 1.14 draw it: they put the reset code after
     * each piece, so a sign at the piece's end takes the code's sign and its letter is drawn.
     */
    public static String closedPiece(String text) {
        return text.isEmpty() ? text : piece(text + "\u00a7r");
    }

    /** {@link #piece(String)}, or with {@code codes} false a section sign alone, as in {@link #visible}. */
    public static String piece(String text, boolean codes) {
        if (text.indexOf('\u00a7') < 0) {
            return text;
        }
        StringBuilder out = new StringBuilder(text.length());
        for (int k = 0; k < text.length();) {
            int c = text.codePointAt(k);
            k += Character.charCount(c);
            if (c != '\u00a7') {
                out.appendCodePoint(c);
            } else if (codes && k < text.length()) {
                k += Character.charCount(text.codePointAt(k));
            }
        }
        return out.toString();
    }

    /** Letters and spaces in their plain forms: NFKC, and the dot alphabet's blank as a space. */
    static String plain(String line) {
        return Normalizer.normalize(line, Normalizer.Form.NFKC).replace('\u2800', ' ');
    }

    private static Result checkVisible(Lists l, View view, String language) {
        String line = view.text;
        if (line.length() > MAX_LINE) {
            // Never half a character: a pair that the limit would split goes whole to the tail.
            int cut = MAX_LINE;
            if (Character.isHighSurrogate(line.charAt(cut - 1)) && Character.isLowSurrogate(line.charAt(cut))) {
                cut--;
            }
            Result head = checkVisible(l, view.head(cut), language);
            return head.kind == Kind.HIDDEN ? head : new Result(Kind.CHANGED, head.text + "\u2026");
        }
        // A scam hides the whole line.
        String latin = " " + phrase(line, false) + " ";
        String cyr = " " + phrase(line, true) + " ";
        for (String p : l.scam) {
            String padded = " " + p + " ";
            if (latin.contains(padded) || cyr.contains(padded)) {
                return new Result(Kind.HIDDEN, Texts.scamHidden(language));
            }
        }
        StringBuilder out = new StringBuilder(line.length());
        boolean changed = false;
        int i = 0;
        int n = line.length();
        while (i < n) {
            char c = line.charAt(i);
            if (Character.isWhitespace(c)) {
                out.append(view.kept(i, i + 1));
                i++;
                continue;
            }
            int end = i;
            while (end < n && !Character.isWhitespace(line.charAt(end))) {
                end++;
            }
            String chunk = line.substring(i, end);
            if (isCode(l, chunk)) {
                out.append(view.kept(i, end));
            } else if (isLink(l, chunk)) {
                out.append(Texts.linkHidden(language));
                changed = true;
            } else {
                // Letters spaced out one by one ("f u c k", or with dots) are joined first, also
                // after an opening bracket or quote.
                int start = i;
                while (start < end && isEdgePunct(line.charAt(start))) {
                    start++;
                }
                int join = joinedEnd(line, start);
                if (join > start && swear(l, letters(line.substring(start, join)))) {
                    out.append(view.kept(i, start)).append(stars(line.substring(start, join)));
                    changed = true;
                    i = join;
                    continue;
                } else {
                    changed |= starWords(l, view, i, end, out);
                }
            }
            i = end;
        }
        return changed ? new Result(Kind.CHANGED, out.toString()) : new Result(Kind.KEPT, line);
    }

    /**
     * One of our worlds' codes: never changed. A code is random, so a chunk of its shape counts
     * only when it has {@link #CODE_DISTINCT} different characters or more (a word padded out
     * with dashes has far fewer) and no run of letters and digits in it, four or longer, reads
     * as a swear word, whole or split where the letters' case changes: a few random codes in
     * ten thousand have one, and show starred.
     */
    static boolean isCode(Lists l, String chunk) {
        String t = trimPunct(chunk);
        if (t.length() != CODE_LENGTH) {
            return false;
        }
        Set<Character> seen = new HashSet<Character>();
        for (int k = 0; k < t.length(); k++) {
            char c = t.charAt(k);
            boolean ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-';
            if (!ok) {
                return false;
            }
            seen.add(c);
        }
        if (seen.size() < CODE_DISTINCT) {
            return false;
        }
        int start = 0;
        int runCase = 0;
        for (int k = 0; k <= t.length(); k++) {
            char c = k < t.length() ? t.charAt(k) : '_';
            int letterCase = c >= 'a' && c <= 'z' ? 1 : c >= 'A' && c <= 'Z' ? 2 : 0;
            boolean digit = c >= '0' && c <= '9';
            boolean goesOn = digit || (letterCase != 0 && (runCase == 0 || letterCase == runCase));
            if (!goesOn) {
                if (k - start >= 4 && swear(l, t.substring(start, k))) {
                    return false;
                }
                start = letterCase != 0 ? k : k + 1;
                runCase = letterCase;
            } else if (letterCase != 0) {
                runCase = letterCase;
            }
        }
        for (String run : t.split("[_-]")) {
            if (run.length() >= 4 && swear(l, run)) {
                return false;
            }
        }
        return true;
    }

    /**
     * An address of a site: a scheme, {@code www.}, or a name ending in a known zone anywhere in
     * the chunk ("link:discord.gg/x", "//site.com", "{site.com}").
     */
    static boolean isLink(Lists l, String chunk) {
        String lower = chunk.toLowerCase(Locale.ROOT);
        if (lower.contains("://") || trimPunct(lower).startsWith("www.")) {
            return true;
        }
        int n = lower.length();
        int k = 0;
        while (k < n) {
            if (!hostChar(lower.charAt(k))) {
                k++;
                continue;
            }
            int end = k;
            while (end < n && hostChar(lower.charAt(end))) {
                end++;
            }
            String run = trimEdges(lower.substring(k, end));
            // "www." anywhere in a name ("x-www.site", "orwww.site"), not only at its start.
            int www = run.indexOf("www.");
            if ((www >= 0 && www + 4 < run.length()) || isHost(l, run)) {
                return true;
            }
            k = end;
        }
        return false;
    }

    private static boolean hostChar(char c) {
        return Character.isLetterOrDigit(c) || c == '.' || c == '-';
    }

    private static boolean isHost(Lists l, String host) {
        int dot = host.lastIndexOf('.');
        if (dot <= 0 || dot == host.length() - 1) {
            return false;
        }
        String name = host.substring(0, dot);
        String zone = host.substring(dot + 1);
        // A zone written with the other alphabet's look-alikes or with accents ("c\u043em",
        // "c\u00f3m") is read as the plain one too.
        StringBuilder plainZone = new StringBuilder(zone.length());
        for (int k = 0; k < zone.length(); k++) {
            plainZone.append(fromCyrillic(bare(zone.charAt(k))));
        }
        boolean known = l.tlds.contains(zone) || l.tlds.contains(plainZone.toString());
        return known && Character.isLetterOrDigit(name.charAt(name.length() - 1));
    }

    private static String trimPunct(String s) {
        int a = 0;
        int b = s.length();
        while (a < b && isEdgePunct(s.charAt(a))) {
            a++;
        }
        while (b > a && isEdgePunct(s.charAt(b - 1))) {
            b--;
        }
        return s.substring(a, b);
    }

    private static boolean isEdgePunct(char c) {
        return c == '.' || c == ',' || c == '!' || c == '?' || c == ':' || c == ';' || c == '(' || c == ')'
            || c == '"' || c == '\'' || c == '[' || c == ']' || c == '<' || c == '>' || c == '\u00ab' || c == '\u00bb';
    }

    /**
     * Where a run of single letters starting at {@code from} ends ("f u c k", or with dots): three
     * or more one-letter pieces apart by any kind of space or the marks of {@link #isGap}; else
     * {@code from}.
     */
    static int joinedEnd(String line, int from) {
        int i = from;
        int n = line.length();
        int pieces = 0;
        int lastEnd = from;
        while (i < n) {
            if (!Character.isLetterOrDigit(line.charAt(i))) {
                break;
            }
            if (i + 1 < n && Character.isLetterOrDigit(line.charAt(i + 1))) {
                break;
            }
            pieces++;
            lastEnd = i + 1;
            int j = i + 1;
            int gap = 0;
            while (j < n && isGap(line.charAt(j)) && gap < 3) {
                j++;
                gap++;
            }
            if (gap == 0) {
                break;
            }
            i = j;
        }
        return pieces >= 3 ? lastEnd : from;
    }

    private static boolean isGap(char c) {
        // Any kind of space, the blank of the dot alphabet, and the marks people put between letters.
        return Character.isWhitespace(c) || Character.isSpaceChar(c) || c == '\u2800' || c == '.' || c == '*'
            || c == '-' || c == '_' || c == ',' || c == '+' || c == '/' || c == '|' || c == '~';
    }

    /** The letters and digits of a piece of text. */
    private static String letters(String s) {
        StringBuilder b = new StringBuilder();
        for (int k = 0; k < s.length(); k++) {
            char c = s.charAt(k);
            if (Character.isLetterOrDigit(c) || c == '@' || c == '$') {
                b.append(c);
            }
        }
        return b.toString();
    }

    /**
     * Adds the chunk between these places with each swear word in it as stars, all else as it
     * came; whether any was.
     */
    private static boolean starWords(Lists l, View view, int from, int to, StringBuilder out) {
        boolean any = false;
        int i = from;
        while (i < to) {
            int end = i;
            while (end < to && wordChar(view.text.charAt(end))) {
                end++;
            }
            if (end == i) {
                end++;
                out.append(view.kept(i, end));
            } else if (swear(l, view.text.substring(i, end))) {
                out.append(stars(view.text.substring(i, end)));
                any = true;
            } else {
                out.append(view.kept(i, end));
            }
            i = end;
        }
        return any;
    }

    private static boolean wordChar(char c) {
        return Character.isLetterOrDigit(c) || c == '@' || c == '$' || c == '*';
    }

    /** Whether a word is a swear word, read in either alphabet. */
    static boolean swear(Lists l, String word) {
        if (word.isEmpty() || isNumber(word)) {
            return false;
        }
        return swearForm(l, fold(word, false)) || swearForm(l, fold(word, true));
    }

    /** A number is a price, a count or a place, whatever letters its digits look like. */
    private static boolean isNumber(String word) {
        for (int k = 0; k < word.length(); k++) {
            char c = word.charAt(k);
            if (c < '0' || c > '9') {
                return false;
            }
        }
        return true;
    }

    private static boolean swearForm(Lists l, String form) {
        if (form.length() < 2) {
            return false;
        }
        if (l.words.contains(form)) {
            return true;
        }
        // An allowed word at the start hides only the roots inside it: what follows is still read.
        String rest = form;
        for (String a : l.allow) {
            if (form.startsWith(a) && form.length() - a.length() < rest.length()) {
                rest = form.substring(a.length());
            }
        }
        for (String r : l.roots) {
            if (rest.startsWith(r) || (r.length() >= 4 && rest.contains(r))) {
                return true;
            }
        }
        return false;
    }

    private static String stars(String s) {
        StringBuilder b = new StringBuilder(s.length());
        for (int k = 0; k < s.length(); k++) {
            char c = s.charAt(k);
            b.append(Character.isWhitespace(c) ? c : '*');
        }
        return b.toString();
    }

    /**
     * A word folded: lower case, yo as ye, stars dropped; with {@code cyrillic}
     * the Latin letters and digits that look like the other alphabet's read as those (x and y among them),
     * else the digits read as Latin letters ("fu<k", "sh1t") and, in a word that has a Latin
     * letter, the other alphabet's look-alikes as Latin too.
     */
    static String fold(String word, boolean cyrillic) {
        StringBuilder b = new StringBuilder(word.length());
        String lower = bare(word.toLowerCase(Locale.ROOT));
        boolean mixed = false;
        for (int k = 0; k < lower.length() && !mixed; k++) {
            char c = lower.charAt(k);
            mixed = c >= 'a' && c <= 'z';
        }
        for (int k = 0; k < lower.length(); k++) {
            char c = lower.charAt(k);
            if (c == '*') {
                continue;
            }
            if (c == '\u0451') {
                c = '\u0435';
            }
            b.append(cyrillic ? toCyrillic(c) : toLatin(mixed ? fromCyrillic(c) : c));
        }
        return b.toString();
    }

    /** The text with each Latin letter's accents taken off ("b\u00e1d" as "bad"); other letters stay. */
    static String bare(String text) {
        StringBuilder b = null;
        for (int k = 0; k < text.length(); k++) {
            char c = text.charAt(k);
            char d = bare(c);
            if (d != c && b == null) {
                b = new StringBuilder(text.length());
                b.append(text, 0, k);
            }
            if (b != null) {
                b.append(d);
            }
        }
        return b == null ? text : b.toString();
    }

    /**
     * A Latin letter drawn with accents as the letter alone; any other character, a letter of
     * another alphabet with its marks included (short i, yo), as it is.
     */
    private static char bare(char c) {
        if (c < 0x80 || Character.isSurrogate(c)) {
            return c;
        }
        String d = Normalizer.normalize(String.valueOf(c), Normalizer.Form.NFD);
        char base = d.charAt(0);
        if (d.length() < 2 || base >= 0x80 || !Character.isLetter(base)) {
            return c;
        }
        for (int k = 1; k < d.length(); k++) {
            if (Character.getType(d.charAt(k)) != Character.NON_SPACING_MARK) {
                return c;
            }
        }
        return base;
    }

    private static char toLatin(char c) {
        switch (c) {
            case '0':
                return 'o';
            case '1':
                return 'i';
            case '3':
                return 'e';
            case '4':
            case '@':
                return 'a';
            case '5':
            case '$':
                return 's';
            case '7':
                return 't';
            default:
                return c;
        }
    }

    /** A letter of the other alphabet that looks like a Latin one, as that Latin letter. */
    private static char fromCyrillic(char c) {
        switch (c) {
            case '\u0430':
                return 'a';
            case '\u0432':
                return 'b';
            case '\u0441':
                return 'c';
            case '\u0435':
                return 'e';
            case '\u043d':
                return 'h';
            case '\u0456':
                return 'i';
            case '\u0458':
                return 'j';
            case '\u043a':
                return 'k';
            case '\u043c':
                return 'm';
            case '\u043e':
                return 'o';
            case '\u0440':
                return 'p';
            case '\u0455':
                return 's';
            case '\u0442':
                return 't';
            case '\u0443':
                return 'y';
            case '\u0445':
                return 'x';
            default:
                return c;
        }
    }

    private static char toCyrillic(char c) {
        switch (c) {
            case 'a':
            case '@':
                return '\u0430';
            case 'b':
                return '\u0432';
            case 'c':
                return '\u0441';
            case 'e':
                return '\u0435';
            case 'h':
                return '\u043d';
            case 'k':
                return '\u043a';
            case 'm':
                return '\u043c';
            case 'o':
            case '0':
                return '\u043e';
            case 'p':
                return '\u0440';
            case 't':
                return '\u0442';
            case 'x':
                return '\u0445';
            case 'y':
            case 'u':
                return '\u0443';
            case '3':
                return '\u0437';
            case '4':
                return '\u0447';
            case '6':
                return '\u0431';
            default:
                return c;
        }
    }

    /** A line folded for phrases: each word folded, one space between words. */
    static String phrase(String text, boolean cyrillic) {
        StringBuilder b = new StringBuilder(text.length());
        int i = 0;
        int n = text.length();
        while (i < n) {
            char c = text.charAt(i);
            if (!Character.isLetterOrDigit(c) && c != '@' && c != '$' && c != '/' && c != '.') {
                i++;
                continue;
            }
            int end = i;
            while (end < n) {
                char d = text.charAt(end);
                if (!Character.isLetterOrDigit(d) && d != '@' && d != '$' && d != '/' && d != '.') {
                    break;
                }
                end++;
            }
            String word = text.substring(i, end);
            // A dot or a slash at an edge is punctuation, inside it is part of an address.
            word = trimEdges(word);
            if (!word.isEmpty()) {
                if (b.length() > 0) {
                    b.append(' ');
                }
                String f = fold(word, cyrillic);
                b.append(f);
            }
            i = end;
        }
        return b.toString();
    }

    private static String trimEdges(String w) {
        int a = 0;
        int b = w.length();
        while (a < b && (w.charAt(a) == '.' || w.charAt(a) == '/')) {
            a++;
        }
        while (b > a && (w.charAt(b - 1) == '.' || w.charAt(b - 1) == '/')) {
            b--;
        }
        return w.substring(a, b);
    }
}
