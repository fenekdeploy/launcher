package to.fenek.link;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import org.junit.jupiter.api.Test;

class HintTest {
    private static final List<Need.Mod> NEED = Arrays.asList(
            new Need.Mod("create", "Create"),
            new Need.Mod("lesnoe_core", "Lesnoe Core"),
            new Need.Mod("a", "A"),
            new Need.Mod("b", "B"),
            new Need.Mod("c", "C"));

    @Test
    void the_catalog_s_answer_is_read_only_in_its_shape() {
        Need need = Need.read("{\"ok\":true,\"mods\":2,\"ready\":true,\"play\":\"lesnoe\","
                + "\"need\":[{\"id\":\"create\",\"name\":\"Create\"}]}");
        assertNotNull(need);
        assertTrue(need.ready);
        assertEquals("lesnoe", need.play);
        assertEquals("create", need.mods.get(0).id);
        assertFalse(Need.read("{\"ready\":false,\"play\":\"12\",\"need\":[]}").ready);
        assertNull(Need.read("{\"ready\":true,\"play\":\"../x\",\"need\":[]}"));
        assertNull(Need.read("{\"ready\":true,\"play\":\"x\",\"need\":[{\"id\":\"A B\",\"name\":\"x\"}]}"));
        assertNull(Need.read("{\"ready\":true,\"play\":\"x\",\"need\":[{\"id\":\"a\",\"name\":\"\\u0007\"}]}"));
        assertNull(Need.read("{\"ready\":\"yes\",\"play\":\"x\",\"need\":[]}"));
        assertNull(Need.read("not json"));
        assertNull(Need.read("[]"));
    }

    @Test
    void only_a_game_known_to_lack_mods_is_turned_away() {
        Set<String> none = Collections.emptySet();
        assertEquals(5, Gate.missing("vanilla", none, NEED).size());
        assertEquals(0, Gate.missing("fabric", none, NEED).size());
        assertEquals(0, Gate.missing(null, none, NEED).size());
        Set<String> fenek = new HashSet<>(Arrays.asList(Gate.FENEK, "fenek:mods/create", "fenek:mods/a",
                "fenek:mods/b", "fenek:mods/c"));
        List<Need.Mod> missing = Gate.missing("fabric", fenek, NEED);
        assertEquals(1, missing.size());
        assertEquals("lesnoe_core", missing.get(0).id);
        assertEquals(0, Gate.missing("vanilla", none, Collections.<Need.Mod>emptyList()).size());
    }

    @Test
    void the_hint_names_the_mods_and_the_link_in_the_player_s_language() {
        assertEquals("You’re missing some mods: Create, Lesnoe Core and 3 more. Join with one click through"
                + " Fenek and it sets everything up for you: fenek.to/play/lesnoe",
                Hint.text("en_us", NEED, "lesnoe"));
        assertEquals("Не хватает модов: Create, Lesnoe Core и ещё 3. Зайди одной кнопкой через Fenek,"
                + " всё поставится само: fenek.to/play/lesnoe",
                Hint.text("ru_ru", NEED, "lesnoe"));
        assertTrue(Hint.text("ru_ru", NEED.subList(0, 1), "7").startsWith("Не хватает мода: Create. "));
        assertTrue(Hint.text("en_gb", NEED.subList(0, 3), "7").contains("Create, Lesnoe Core and A."));
        // A language without its catalog takes the source words.
        assertTrue(Hint.text("xx_yy", NEED.subList(0, 2), "7").contains("Create and Lesnoe Core."));
    }
}
