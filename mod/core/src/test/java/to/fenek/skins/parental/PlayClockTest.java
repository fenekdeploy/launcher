package to.fenek.skins.parental;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.junit.jupiter.api.Test;

class PlayClockTest {
    static final long MIN = 60_000;

    @Test
    void each_step_comes_once_and_more_time_starts_again() {
        PlayClock.State s = new PlayClock.State();
        long end = 100 * MIN;
        assertEquals(PlayClock.Step.NONE, PlayClock.step(s, end, end - 30 * MIN));
        assertEquals(PlayClock.Step.FIVE, PlayClock.step(s, end, end - 5 * MIN));
        assertEquals(PlayClock.Step.NONE, PlayClock.step(s, end, end - 4 * MIN));
        assertEquals(PlayClock.Step.ONE, PlayClock.step(s, end, end - MIN + 1));
        assertEquals(PlayClock.Step.NONE, PlayClock.step(s, end, end - 1));
        assertEquals(PlayClock.Step.QUIT, PlayClock.step(s, end, end));
        assertEquals(PlayClock.Step.NONE, PlayClock.step(s, end, end + 5000));
        // More time: the steps come again for the new end.
        long later = end + 15 * MIN;
        assertEquals(PlayClock.Step.NONE, PlayClock.step(s, later, end + 5000));
        assertEquals(PlayClock.Step.FIVE, PlayClock.step(s, later, later - 4 * MIN));
        // No end today.
        assertEquals(PlayClock.Step.NONE, PlayClock.step(s, 0, later));
    }

    @Test
    void a_game_started_late_gets_only_the_last_step() {
        PlayClock.State s = new PlayClock.State();
        long end = 100 * MIN;
        assertEquals(PlayClock.Step.ONE, PlayClock.step(s, end, end - 30_000));
        assertEquals(PlayClock.Step.QUIT, PlayClock.step(new PlayClock.State(), end, end + MIN));
    }

    @Test
    void the_file_is_read_with_care() {
        long now = 1_800_000_000_000L;
        assertEquals(now + MIN, PlayClock.parse("{\"endsAt\":" + (now + MIN) + "}", now));
        assertEquals(0, PlayClock.parse("{\"endsAt\":0}", now));
        assertEquals(0, PlayClock.parse("{\"endsAt\":\"soon\"}", now));
        assertEquals(0, PlayClock.parse("{\"endsAt\":-5}", now));
        assertEquals(0, PlayClock.parse("{\"endsAt\":" + (now + 2 * PlayClock.LONGEST_MS) + "}", now));
        assertEquals(0, PlayClock.parse("not json", now));
        assertEquals(0, PlayClock.parse("[1]", now));
    }

    @Test
    void the_words_follow_the_game_language() {
        assertEquals("\u041e\u0441\u0442\u0430\u043b\u043e\u0441\u044c 5 \u043c\u0438\u043d\u0443\u0442", Texts.fiveMinutesLeft("ru_ru"));
        assertEquals("\u041e\u0441\u0442\u0430\u043b\u0430\u0441\u044c 1 \u043c\u0438\u043d\u0443\u0442\u0430", Texts.oneMinuteLeft("ru_ru"));
        assertEquals("5 minutes left", Texts.fiveMinutesLeft("qq_qq"));
        assertEquals("1 minute left", Texts.oneMinuteLeft(null));
        assertEquals("[link hidden]", Texts.linkHidden("en_gb"));
    }
}
