package to.fenek.skins.parental;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import org.junit.jupiter.api.Test;

class ChatGuardTest {
    /** A small list in the launcher's format, with the words in escapes. */
    static final String LIST = "{\"roots\":[\"\\u0445\\u0443\\u0439\",\"\\u043f\\u0438\\u0437\\u0434\",\"fuck\",\"shit\"],"
        + "\"words\":[\"\\u0431\\u043b\\u044f\"],"
        + "\"allow\":[\"shitake\"],"
        + "\"scam\":[\"free robux\",\"\\u0431\\u0435\\u0441\\u043f\\u043b\\u0430\\u0442\\u043d\\u044b\\u0435 \\u0430\\u043b\\u043c\\u0430\\u0437\\u044b\",\"microsoft.com/link\"],"
        + "\"tlds\":[\"com\",\"gg\",\"ru\",\"net\",\"xyz\"]}";

    static ChatGuard.Lists lists() {
        ChatGuard.Lists l = ChatGuard.parse(LIST);
        assertNotNull(l);
        return l;
    }

    static ChatGuard.Result check(String line) {
        return ChatGuard.check(lists(), line, "ru_ru");
    }

    @Test
    void swear_words_become_stars_and_the_rest_stays() {
        ChatGuard.Result r = check("\u0442\u044b \u0445\u0443\u0439\u043b\u043e, \u0438\u0434\u0438 \u043e\u0442\u0441\u044e\u0434\u0430");
        assertEquals(ChatGuard.Kind.CHANGED, r.kind);
        assertEquals("\u0442\u044b *****, \u0438\u0434\u0438 \u043e\u0442\u0441\u044e\u0434\u0430", r.text);
        assertEquals("what the ****", check("what the FUCK").text);
        assertEquals(ChatGuard.Kind.KEPT, check("\u0433\u043e \u043a\u043e \u043c\u043d\u0435 \u043d\u0430 \u0431\u0430\u0437\u0443").kind);
    }

    @Test
    void look_alike_letters_digits_and_spacing_are_seen_through() {
        // Latin x, y with the other alphabet's short i; digits for letters; letters spaced out.
        assertEquals("***", check("xy\u0439").text);
        assertEquals("****", check("sh1t").text);
        // Spaced letters keep their spaces.
        assertEquals("* * * *", check("f u c k").text);
        assertEquals("ok ***** ok", check("ok \u0445.\u0443.\u0439 ok").text);
        // A word the writer already masked stays as written.
        assertEquals(ChatGuard.Kind.KEPT, check("fu*k").kind);
        // A whole word on the list, and an allowed one that starts like a root.
        assertEquals("***", check("\u0431\u043b\u044f").text);
        assertEquals(ChatGuard.Kind.KEPT, check("shitake soup").kind);
        assertEquals(ChatGuard.Kind.KEPT, check("\u0431\u043b\u044e\u0434\u043e").kind);
    }

    @Test
    void links_are_hidden_but_numbers_and_codes_are_not() {
        assertEquals("\u0442\u0443\u0442: [\u0441\u0441\u044b\u043b\u043a\u0430 \u0441\u043a\u0440\u044b\u0442\u0430]", check("\u0442\u0443\u0442: free-stuff.xyz/get").text);
        assertEquals("[\u0441\u0441\u044b\u043b\u043a\u0430 \u0441\u043a\u0440\u044b\u0442\u0430]", check("https://x").text);
        assertEquals("[\u0441\u0441\u044b\u043b\u043a\u0430 \u0441\u043a\u0440\u044b\u0442\u0430]", check("discord.gg/abc").text);
        assertEquals("[\u0441\u0441\u044b\u043b\u043a\u0430 \u0441\u043a\u0440\u044b\u0442\u0430]", check("www.example").text);
        assertEquals(ChatGuard.Kind.KEPT, check("\u0432\u0435\u0440\u0441\u0438\u044f 1.21.4, 3.5 \u0441\u0435\u0440\u0434\u0435\u0447\u043a\u0430").kind);
        assertEquals(ChatGuard.Kind.KEPT, check("\u043d\u0443 \u0442.\u0435. \u0434\u0430").kind);
        // Our worlds' codes and the words around them stay.
        String code = "\u043a\u043e\u0434 \u043e\u0442 \u043c\u0438\u0440\u0430: Ab3dEf5gH7iJ9kLmN0pQ2r";
        assertEquals(ChatGuard.Kind.KEPT, check(code).kind);
        // A code's shape alone is not a code: swear words made up to its length are read.
        assertEquals(ChatGuard.Kind.CHANGED, check("\u043a\u043e\u0434 \u043f\u0440\u0438\u0433\u043b\u0430\u0448\u0435\u043d\u0438\u044f fuckshitfuckshit_ab-cd").kind);
    }

    @Test
    void words_apart_by_a_blank_filler_are_read_apart_and_together() {
        for (String filler : new String[] {"\u3164", "\u115f", "\u1160", "\uffa0"}) {
            assertEquals(ChatGuard.Kind.HIDDEN, ChatGuard.check(lists(), "free" + filler + "robux", "en_us").kind);
            assertEquals(ChatGuard.Kind.CHANGED, ChatGuard.check(lists(), "fu" + filler + "ck", "en_us").kind);
            assertEquals(ChatGuard.Kind.KEPT, ChatGuard.check(lists(), "good" + filler + "day", "en_us").kind);
        }
    }

    @Test
    void a_sign_at_a_closed_piece_s_end_draws_the_reset_s_letter() {
        assertEquals("r", ChatGuard.closedPiece("\u00a7"));
        assertEquals("abr", ChatGuard.closedPiece("\u00a7ca\u00a7lb\u00a7"));
        assertEquals("ab", ChatGuard.closedPiece("ab"));
        assertEquals("", ChatGuard.closedPiece(""));
    }

    @Test
    void a_scam_hides_the_whole_line() {
        ChatGuard.Result r = check("FREE R0BUX here!!!");
        assertEquals(ChatGuard.Kind.HIDDEN, r.kind);
        assertEquals("\u0421\u043a\u0440\u044b\u0442\u043e: \u043f\u043e\u0445\u043e\u0436\u0435 \u043d\u0430 \u043e\u0431\u043c\u0430\u043d", r.text);
        assertEquals(ChatGuard.Kind.HIDDEN, check("\u0411\u0415\u0421\u041f\u041b\u0410\u0422\u041d\u042b\u0415   \u0430\u043b\u043c\u0430\u0437\u044b \u0442\u0443\u0442").kind);
        assertEquals(ChatGuard.Kind.HIDDEN, check("go to microsoft.com/link and type the code").kind);
        // Part of another word is not the phrase.
        assertEquals(ChatGuard.Kind.KEPT, check("free robuxes are not a thing? no, freerobux").kind);
        assertEquals("Hidden: looks like a scam", ChatGuard.check(lists(), "free robux", "en_us").text);
    }

    @Test
    void an_unreadable_list_keeps_the_safe_chat_on_with_links_hidden() {
        ChatGuard.Lists kept = lists();
        assertTrue(ChatGuard.orEmpty(kept) == kept);
        ChatGuard.Lists empty = ChatGuard.orEmpty(ChatGuard.parse("[]"));
        assertNotNull(empty);
        ChatGuard.Result link = ChatGuard.check(empty, "go to https://example.com now", "en_us");
        assertEquals(ChatGuard.Kind.CHANGED, link.kind);
        assertFalse(link.text.contains("example"));
        assertEquals(ChatGuard.Kind.CHANGED, ChatGuard.check(empty, "www.example.com", "en_us").kind);
        assertEquals(ChatGuard.Kind.KEPT, ChatGuard.check(empty, "hello there", "en_us").kind);
    }

    @Test
    void junk_lists_are_refused_and_long_lines_are_bounded() {
        assertNull(ChatGuard.parse("[]"));
        assertNull(ChatGuard.parse("{\"roots\":\"x\"}"));
        assertNull(ChatGuard.parse("{\"roots\":[1]}"));
        assertNull(ChatGuard.parse("{\"roots\":[\"\"]}"));
        StringBuilder big = new StringBuilder("{\"roots\":[");
        for (int i = 0; i < ChatGuard.MAX_ENTRIES + 1; i++) {
            big.append(i == 0 ? "" : ",").append("\"a").append(i).append('"');
        }
        assertNull(ChatGuard.parse(big.append("]}").toString()));
        assertNotNull(ChatGuard.parse("{}"));
        StringBuilder line = new StringBuilder();
        for (int i = 0; i < 2000; i++) {
            line.append("ok ");
        }
        // A very long line keeps its first part only, checked: the rest, never looked at,
        // is never shown.
        ChatGuard.Result longLine = check(line + "fuck");
        assertEquals(ChatGuard.Kind.CHANGED, longLine.kind);
        assertEquals(ChatGuard.MAX_LINE + 1, longLine.text.length());
        assertFalse(longLine.text.contains("fuck"), "the tail is dropped");
        ChatGuard.Result head = check("fuck " + line);
        assertEquals(ChatGuard.Kind.CHANGED, head.kind);
        assertTrue(head.text.startsWith("**** ok"), head.text.substring(0, 10));
        assertEquals(ChatGuard.Kind.KEPT, check(line.substring(0, ChatGuard.MAX_LINE)).kind);
        // A character of two UTF-16 units across the limit is not cut in half.
        StringBuilder emoji = new StringBuilder();
        for (int i = 0; i < ChatGuard.MAX_LINE - 1; i++) {
            emoji.append('a');
        }
        emoji.append("\uD83D\uDE00 and more");
        String cut = check(emoji.toString()).text;
        assertTrue(cut.endsWith("a\u2026"), cut.substring(cut.length() - 3));
        for (int i = 0; i < cut.length(); i++) {
            if (Character.isHighSurrogate(cut.charAt(i))) {
                assertTrue(i + 1 < cut.length() && Character.isLowSurrogate(cut.charAt(i + 1)));
            }
        }
        assertTrue(ChatGuard.isCode(lists(), "Ab3dEf5gH7iJ9kLmN0pQ2r."));
        assertFalse(ChatGuard.isCode(lists(), "Ab3dEf5gH7iJ9kLmN0pQ2"));
    }

    @Test
    void only_a_random_code_is_left_alone() {
        // A swear word padded out to a code's length, or inside one, is read like any word.
        assertEquals(ChatGuard.Kind.CHANGED, check("_______fuck__________").kind);
        assertEquals(ChatGuard.Kind.CHANGED, check("x7Q2kp9Zw3_fuck_9XrT4m").kind);
        assertEquals(ChatGuard.Kind.CHANGED, check("x7Q2kp9Zw3mfuckR4tY8Lq").kind);
        assertEquals(ChatGuard.Kind.CHANGED, check("X7Q2KP9ZW3FUCKR4tY8Lqz").kind);
        // Random codes, whatever their letters, stay as they are.
        java.util.Random random = new java.util.Random(7);
        String alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        int kept = 0;
        for (int i = 0; i < 20_000; i++) {
            StringBuilder code = new StringBuilder();
            for (int k = 0; k < ChatGuard.CODE_LENGTH; k++) {
                code.append(alphabet.charAt(random.nextInt(alphabet.length())));
            }
            kept += ChatGuard.isCode(lists(), code.toString()) ? 1 : 0;
        }
        assertTrue(kept >= 19_990, "random codes kept: " + kept);
    }

    @Test
    void accents_and_look_alike_zones_do_not_hide_a_word_or_a_link() {
        assertEquals("****", check("f\u00facK").text);
        assertEquals(ChatGuard.Kind.HIDDEN, check("fr\u00e9e robux").kind);
        String hidden = check("example.com").text;
        assertEquals(hidden, check("example.c\u043em").text);
        assertEquals(hidden, check("example.\u0441om/login").text);
        assertEquals(hidden, check("example.c\u00f3m").text);
        // Letters of the other alphabet keep their own marks: short i and yo are not bare.
        assertEquals("***", check("x\u0443\u0439").text);
    }

    @Test
    void characters_that_draw_nothing_and_colour_codes_never_split_a_word() {
        String hidden = "[\u0441\u0441\u044b\u043b\u043a\u0430 \u0441\u043a\u0440\u044b\u0442\u0430]";
        assertEquals("****", check("f\u200Buck").text);
        assertEquals("****", check("f\u00ADuck").text);
        assertEquals("****", check("f\u2060u\uFEFFck").text);
        assertEquals("****", check("f\u00A7ruck").text);
        assertEquals("****", check("f\u200Bu\u200Bc\u200Bk").text);
        assertEquals(hidden, check("evil.c\u200Bom").text);
        assertEquals(hidden, check("https:\u200B//x").text);
        assertEquals(ChatGuard.Kind.HIDDEN, check("free rob\u200Bux").kind);
        // A line with nothing to change keeps every character it came with.
        String family = "\uD83D\uDC68\u200D\uD83D\uDC69\u200D\uD83D\uDC67 \u00A7ahi";
        ChatGuard.Result kept = check(family);
        assertEquals(ChatGuard.Kind.KEPT, kept.kind);
        assertEquals(family, kept.text);
        // A pair past the BMP that is a format character goes whole.
        assertEquals("fuck", ChatGuard.visible("fu\uDB40\uDC20ck"));
    }

    @Test
    void links_with_a_query_or_a_fragment_long_words_and_words_after_an_allowed_one() {
        String hidden = "[\u0441\u0441\u044b\u043b\u043a\u0430 \u0441\u043a\u0440\u044b\u0442\u0430]";
        assertEquals(hidden, check("evil.com?id=1").text);
        assertEquals(hidden, check("discord.gg#x").text);
        assertEquals(hidden, check("(www.evil.com)").text);
        StringBuilder stars = new StringBuilder();
        StringBuilder letters = new StringBuilder();
        for (int i = 0; i < 61; i++) {
            stars.append('*');
            letters.append('a');
        }
        assertEquals(ChatGuard.Kind.CHANGED, check(stars + "fuck").kind);
        assertEquals(ChatGuard.Kind.CHANGED, check(letters + "fuck").kind);
        assertEquals("***********", check("shitakeshit").text);
        assertEquals(ChatGuard.Kind.KEPT, check("shitakes").kind);
    }

    @Test
    void marks_drawn_on_a_letter_never_split_a_word() {
        String hidden = "[\u0441\u0441\u044b\u043b\u043a\u0430 \u0441\u043a\u0440\u044b\u0442\u0430]";
        assertEquals("****", check("f\uFE0Fuck").text);
        assertEquals("****", check("f\u180Buck").text);
        assertEquals("****", check("fu\uDB40\uDD00ck").text);
        assertEquals("****", check("f\u0301uck").text);
        assertEquals(hidden, check("evil.c\uFE0Fom").text);
        assertEquals(ChatGuard.Kind.HIDDEN, check("free rob\uFE0Fux").kind);
        // A line with nothing to change keeps its marks.
        for (String line : new String[] {"\u2764\uFE0F ok", "cafe\u0301 \u043f\u0440\u0438\u0432\u0435\u0301\u0442"}) {
            ChatGuard.Result kept = check(line);
            assertEquals(ChatGuard.Kind.KEPT, kept.kind);
            assertEquals(line, kept.text);
        }
    }

    @Test
    void look_alike_letters_of_the_other_alphabet_in_a_latin_word_read_as_latin() {
        assertEquals("****", check("fu\u0441k").text);
        assertEquals("****", check("sh\u0456t").text);
        assertEquals(ChatGuard.Kind.HIDDEN, check("fr3e r\u043Ebux").kind);
        // Words written only in the other alphabet stay as they are.
        assertEquals(ChatGuard.Kind.KEPT, check("\u0441\u043e\u043a \u0438 \u0441\u0443\u043f").kind);
        assertEquals(ChatGuard.Kind.KEPT, check("\u0433\u043e \u043a\u043e \u043c\u043d\u0435 \u043d\u0430 \u0431\u0430\u0437\u0443").kind);
    }

    @Test
    void a_link_is_found_whatever_stands_around_its_name() {
        String hidden = "[\u0441\u0441\u044b\u043b\u043a\u0430 \u0441\u043a\u0440\u044b\u0442\u0430]";
        for (String line : new String[] {"link:discord.gg/abc", "//evil.com", "evil.com./a", "{evil.com}", "evil.com\\a"}) {
            assertEquals(hidden, check(line).text, line);
        }
        for (String line : new String[] {"e.g.", "v1.2", "node.js", "and/or", "12:30"}) {
            assertEquals(ChatGuard.Kind.KEPT, check(line).kind, line);
        }
    }

    @Test
    void letters_spaced_out_inside_brackets_or_quotes_are_joined() {
        assertEquals("(* * * *)", check("(f u c k)").text);
        assertEquals("(*******)", check("(f.u.c.k)").text);
        assertEquals("\"* * * *\"", check("\"f u c k\"").text);
        assertEquals(ChatGuard.Kind.KEPT, check("(a b c)").kind);
    }

    @Test
    void letters_spaced_out_by_any_kind_of_space_are_joined() {
        for (String gap : new String[] {"\u00a0", "\u202f", "\u2002", "\u3000", "\u2800", ",", "+", "/"}) {
            String line = "f" + gap + "u" + gap + "c" + gap + "k";
            assertEquals(ChatGuard.Kind.CHANGED, check(line).kind, line);
        }
        assertEquals(ChatGuard.Kind.HIDDEN, check("free\u2800robux").kind);
        assertEquals(ChatGuard.Kind.KEPT, check("a\u00a0b\u00a0c").kind);
    }

    @Test
    void wide_styled_and_other_blank_forms_are_read_as_plain_letters_and_spaces() {
        String hidden = "[\u0441\u0441\u044b\u043b\u043a\u0430 \u0441\u043a\u0440\u044b\u0442\u0430]";
        // Wide letters and a wide dot.
        assertEquals(hidden, check("\uff44\uff49\uff53\uff43\uff4f\uff52\uff44\uff0e\uff47\uff47/abc").text);
        // Words between blanks of other kinds are words of their own.
        for (String gap : new String[] {"\u00a0", "\u202f", "\u2007", "\u2800"}) {
            ChatGuard.Result r = check("what" + gap + "the" + gap + "fuck");
            assertEquals(ChatGuard.Kind.CHANGED, r.kind, "gap " + (int) gap.charAt(0));
            assertTrue(r.text.endsWith("****"), r.text);
            assertEquals(ChatGuard.Kind.CHANGED, check("go" + gap + "discord.gg/abc").kind);
        }
        // "www." inside a name.
        assertEquals(hidden, check("orwww.example").text);
        assertEquals(ChatGuard.Kind.KEPT, check("awww...").kind);
        assertEquals(ChatGuard.Kind.KEPT, check("a\u00a0b\u00a0c").kind);
    }

    /** A line read piece by piece, as the game draws each piece of a line on its own. */
    static ChatGuard.Result pieces(String... pieces) {
        StringBuilder b = new StringBuilder();
        for (String piece : pieces) {
            b.append(ChatGuard.piece(piece));
        }
        return check(b.toString());
    }

    @Test
    void a_colour_sign_at_a_piece_s_end_never_takes_the_next_piece_s_letter() {
        String hidden = "[\u0441\u0441\u044b\u043b\u043a\u0430 \u0441\u043a\u0440\u044b\u0442\u0430]";
        assertEquals("****", pieces("\u00a7", "fuck").text);
        assertEquals(hidden, pieces("https:", "\u00a7", "//evil.", "\u00a7", "com").text);
        assertEquals(ChatGuard.Kind.HIDDEN, pieces("free\u00a7", " robux").kind);
        assertEquals(ChatGuard.Kind.KEPT, pieces("\u00a7chello", " there").kind);
        // Text whose pieces cannot be told apart reads a sign alone.
        assertEquals("fuck", ChatGuard.visible("\u00a7fuck", false));
        assertEquals("cfuck", ChatGuard.visible("\u00a7cfuck", false));
    }

    @Test
    void a_line_read_both_ways_keeps_the_stronger_answer() {
        // Inside a translation's text a sign the game eats with the next letter is read alone,
        // so the second reading is needed to see the address the game draws.
        String line = "discord.g\u00a7xg/abc";
        ChatGuard.Result alone = check(ChatGuard.visible(line, false));
        ChatGuard.Result eaten = check(ChatGuard.visible(line, true));
        assertEquals(ChatGuard.Kind.KEPT, alone.kind);
        assertEquals(ChatGuard.Kind.CHANGED, eaten.kind);
        assertEquals(ChatGuard.Kind.CHANGED, ChatGuard.stronger(alone, eaten).kind);
        assertEquals(ChatGuard.Kind.CHANGED, ChatGuard.stronger(eaten, alone).kind);
        ChatGuard.Result hidden = check("free robux");
        assertEquals(ChatGuard.Kind.HIDDEN, ChatGuard.stronger(eaten, hidden).kind);
        assertEquals(ChatGuard.Kind.HIDDEN, ChatGuard.stronger(hidden, alone).kind);
    }

    @Test
    void text_written_to_be_drawn_backwards_loses_the_signs_that_turn_it() {
        for (char sign : new char[] {'\u202e', '\u202b', '\u2067'}) {
            ChatGuard.Result r = pieces("hi " + sign + "kcuf\u202c");
            assertEquals(ChatGuard.Kind.CHANGED, r.kind);
            assertEquals("hi kcuf", r.text);
        }
        assertEquals(ChatGuard.Kind.KEPT, check("\u0645\u0631\u062d\u0628\u0627 ok\u200f").kind);
    }

    @Test
    void a_changed_line_keeps_the_marks_of_its_other_words() {
        String thai = "\u0e19\u0e49\u0e33 \u0e17\u0e35\u0e48\u0e19\u0e35\u0e48";
        String family = "\uD83D\uDC68\u200D\uD83D\uDC69";
        String wide = "\uff4f\uff4b";
        assertEquals(thai + " **** " + family + " " + wide + "\u00a0!",
                pieces(thai + " fu\u0301ck " + family + " " + wide + "\u00a0!").text);
        // Colour codes and what draws nothing still go.
        assertEquals("ab ****", check("a\u200bb\u00a7a fuck").text);
        // Letters that join into one only next to each other: the line as it was read.
        assertEquals("\uac00 ****", check("\u1100\u1161 fuck").text);
    }

    @Test
    void numbers_are_never_words_and_a_word_in_mixed_case_is_found_in_a_code() {
        ChatGuard.Lists ass = ChatGuard.parse("{\"words\":[\"ass\",\"asses\"],\"roots\":[\"shit\"]}");
        for (String line : new String[] {"x 455 z 45535", "4 5 5", "$455"}) {
            assertEquals(ChatGuard.Kind.KEPT, ChatGuard.check(ass, line, "en_us").kind, line);
        }
        assertEquals("***", ChatGuard.check(ass, "a55", "en_us").text);
        assertEquals("***", ChatGuard.check(ass, "@$$", "en_us").text);
        assertFalse(ChatGuard.isCode(lists(), "x7Q2kp9Zw3_fUcK_9XrT4m"));
        assertFalse(ChatGuard.isCode(lists(), "x7Q2kp9Zw3mFuCkR4tY8Lq"));
    }

    @Test
    void the_shipped_lists_leave_ordinary_words_alone() throws Exception {
        ChatGuard.Lists shipped = ChatGuard.parse(new String(java.nio.file.Files.readAllBytes(
                java.nio.file.Paths.get(System.getProperty("fenek.repo"), "shared", "chat-guard.json")),
                java.nio.charset.StandardCharsets.UTF_8));
        assertNotNull(shipped);
        for (String word : new String[] {
            "\u043a\u043e\u043b\u0435\u0431\u0430\u043d\u0438\u0435", "\u0445\u043b\u0435\u0431\u0430\u043b",
            "\u0437\u0430\u0433\u0440\u0435\u0431\u0430\u043b", "\u0432\u044b\u0433\u0440\u0435\u0431\u0430\u043b",
            "\u043f\u043e\u0433\u0440\u0435\u0431\u0430\u043b\u044c\u043d\u044b\u0439", "\u0425\u0435\u0440\u0441\u043e\u043d",
            "shitake", "snigger", "mishit", "class", "assassin", "Scunthorpe", "cocktail", "455", "grass",
            // Words of the game's own sentences in other languages, which safe chat reads whole.
            "avslutar", "slutningen", "afsluttet", "ansluten", "otpornost", "odporno\u015b\u0107", "z\u00e1porn\u00fd",
            "zloslutni", "porni\u021bi", "xuegu", "\u0442\u0440\u0435\u0431\u0430\u043b\u043e", "p\u00ebrbind\u00ebshit"}) {
            assertEquals(ChatGuard.Kind.KEPT, ChatGuard.check(shipped, word, "en_us").kind, word);
        }
        // An allowed start does not excuse what follows it.
        assertEquals(ChatGuard.Kind.CHANGED, ChatGuard.check(shipped, "mishitfuck", "en_us").kind);
        assertEquals(ChatGuard.Kind.CHANGED, ChatGuard.check(shipped, "slutty", "en_us").kind);
    }

    @Test
    void only_lines_people_wrote_are_chat() {
        assertTrue(ChatGuard.chatKey("chat.type.text"));
        assertTrue(ChatGuard.chatKey("commands.message.display.incoming"));
        assertFalse(ChatGuard.chatKey("death.attack.player"));
        assertFalse(ChatGuard.chatKey("screenshot.success"));
        assertFalse(ChatGuard.chatKey(null));
    }
}
