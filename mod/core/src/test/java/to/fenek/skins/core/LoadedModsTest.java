package to.fenek.skins.core;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

class LoadedModsTest {
    @Test
    void only_ids_fit_for_a_list_are_named() {
        Map<String, String> loaded = new LinkedHashMap<String, String>();
        loaded.put("sodium", "0.7.0+mc26.4");
        loaded.put("Bad Id", "1");
        loaded.put("create", "6.0.\u0007");
        StringBuilder longId = new StringBuilder();
        for (int i = 0; i < 65; i++) longId.append('x');
        loaded.put(longId.toString(), "1");
        LoadedMods.set(loaded);
        List<String[]> named = LoadedMods.entries();
        assertEquals(2, named.size());
        assertArrayEquals(new String[] {"sodium", "0.7.0+mc26.4"}, named.get(0));
        assertArrayEquals(new String[] {"create", "unknown"}, named.get(1));
    }
}
