package to.fenek.skins.core;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.google.gson.JsonElement;
import com.google.gson.JsonParser;
import java.util.ArrayList;
import java.util.List;
import org.junit.jupiter.api.Test;

class DecorModelTest {
    private static final String BOX = "{\"v\":1,\"tex\":[256,256],"
            + "\"bones\":[{\"parent\":null,\"attach\":\"head\",\"pivot\":[0,8,0],\"rot\":[0,0,0]},"
            + "{\"parent\":0,\"attach\":\"head\",\"pivot\":[2,0,0],\"rot\":[0,0,0]}],"
            + "\"boxes\":[{\"bone\":1,\"pivot\":[0,0,0],\"rot\":[0,0,0],\"from\":[0,0,0],\"to\":[1,2,3],"
            + "\"uv\":[[0,0,4,8],null,null,null,null,[4,0,8,8]]}]%s}";

    @SuppressWarnings("deprecation")
    private static JsonElement json(String text) {
        return new JsonParser().parse(text);
    }

    private static DecorModel model(String anim) {
        return DecorModel.parse(json(String.format(BOX, anim)));
    }

    @Test
    void boxesSitWhereTheirBonesHangThem() {
        DecorModel m = model("");
        assertNotNull(m);
        assertTrue(m.uses(DecorModel.Part.HEAD));
        List<float[]> corners = new ArrayList<>();
        List<float[]> uvs = new ArrayList<>();
        m.emit(0, null, (part, xyz, uv, normal) -> {
            assertEquals(DecorModel.Part.HEAD, part);
            corners.add(xyz.clone());
            uvs.add(uv.clone());
        });
        // Two faces drawn, east and north; east is at x = 2 + 1, up from the pivot by 8.
        assertEquals(2, corners.size());
        float[] east = corners.get(0);
        for (int k = 0; k < 4; k++) {
            assertEquals(3f, east[k * 3], 1e-5);
            assertTrue(east[k * 3 + 1] >= 8f && east[k * 3 + 1] <= 10f);
        }
        // The first corner takes the square's top left, in 0..1 of the frame.
        assertEquals(0f, uvs.get(0)[0], 1e-6);
        assertEquals(0f, uvs.get(0)[1], 1e-6);
        assertEquals(4f / 256f, uvs.get(0)[4], 1e-6);
    }

    /** Iris works a face's normal out of its corners' order, as the game's own boxes give it. */
    @Test
    void everyFaceLooksOutOnceItHangsOnThePart() {
        DecorModel m = model("");
        m.emit(0, null, (part, xyz, uv, normal) -> {
            // The part's y runs down, which turns the order round.
            float[] a = new float[3];
            float[] b = new float[3];
            for (int i = 0; i < 3; i++) {
                float sign = i == 1 ? -1f : 1f;
                a[i] = sign * (xyz[3 + i] - xyz[i]);
                b[i] = sign * (xyz[6 + i] - xyz[3 + i]);
            }
            float out = (a[1] * b[2] - a[2] * b[1]) * normal[0] - (a[2] * b[0] - a[0] * b[2]) * normal[1]
                    + (a[0] * b[1] - a[1] * b[0]) * normal[2];
            assertTrue(out > 0f);
        });
    }

    @Test
    void animationsTurnBonesAndLoop() {
        DecorModel m = model(",\"anim\":{\"length\":2,\"tracks\":[{\"bone\":0,\"ch\":\"rot\","
                + "\"keys\":[[0,0,0,0,0],[1,0,1.5707964,0,0],[2,0,0,0,0]]}]}");
        assertNotNull(m);
        float[] add = new float[6];
        m.pose(0.5, 0, add);
        assertEquals(0.785398f, add[1], 1e-4);
        m.pose(2.5, 0, add);
        assertEquals(0.785398f, add[1], 1e-4);
        // Smooth keys pass through their points.
        float[][] keys = {{0, 0, 0, 0, 1}, {1, 1, 0, 0, 1}, {2, 0, 0, 0, 1}};
        assertEquals(1f, DecorModel.sample(keys, 1f, 1), 1e-6);
        assertEquals(0f, DecorModel.sample(keys, 5f, 1), 1e-6);
    }

    @Test
    void brokenOrHostileModelsAreRefused() {
        String[] bad = {
            "{}",
            "[]",
            "{\"v\":2,\"tex\":[256,256],\"bones\":[],\"boxes\":[]}",
            String.format(BOX, "").replace("\"tex\":[256,256]", "\"tex\":[100,256]"),
            String.format(BOX, "").replace("\"attach\":\"head\",\"pivot\":[0,8,0]", "\"attach\":\"tail\",\"pivot\":[0,8,0]"),
            String.format(BOX, "").replace("\"parent\":0", "\"parent\":1"),
            String.format(BOX, "").replace("\"parent\":0,\"attach\":\"head\"", "\"parent\":0,\"attach\":\"body\""),
            String.format(BOX, "").replace("\"to\":[1,2,3]", "\"to\":[1,2,3000]"),
            String.format(BOX, "").replace("\"bone\":1", "\"bone\":7"),
            String.format(BOX, "").replace("[4,0,8,8]", "[4,0,8,999]"),
            String.format(BOX, "").replace("[4,0,8,8]", "[4,0,8]"),
            String.format(BOX, ",\"anim\":{\"length\":0,\"tracks\":[]}"),
            String.format(BOX, ",\"anim\":{\"length\":2,\"tracks\":[{\"bone\":0,\"ch\":\"scale\",\"keys\":[[0,0,0,0,0]]}]}"),
            String.format(BOX, ",\"anim\":{\"length\":2,\"tracks\":[{\"bone\":0,\"ch\":\"rot\",\"keys\":[[1,0,0,0,0],[0,0,0,0,0]]}]}"),
            String.format(BOX, ",\"anim\":{\"length\":2,\"tracks\":[{\"bone\":0,\"ch\":\"rot\",\"keys\":[[0,99,0,0,0]]}]}"),
        };
        for (String text : bad) {
            assertNull(DecorModel.parse(json(text)), text);
        }
    }

    @Test
    void profilesCarryCosmeticsAlone() {
        String hash = String.join("", java.util.Collections.nCopies(32, "ab"));
        String texture = "{\"hash\":\"" + String.join("", java.util.Collections.nCopies(32, "cd")) + "\",\"width\":256,\"height\":512,\"frames\":2,"
                + "\"frame_ms\":[100,200]}";
        Profile p = Profile.parse("Bob", json("{\"nick\":\"Bob\",\"skin\":null,\"cape\":null,\"decor\":["
                + "{\"id\":\"cat_ears\",\"slot\":\"head\",\"model\":{\"hash\":\"" + hash + "\"},\"texture\":" + texture + "},"
                + "{\"id\":\"BAD ID\",\"slot\":\"head\",\"model\":{\"hash\":\"" + hash + "\"},\"texture\":" + texture + "}]}"));
        assertNotNull(p);
        assertEquals(1, p.decor.size());
        assertEquals(2, p.decor.get(0).texture.frames);
        assertEquals(Rules.Kind.DECOR, p.decor.get(0).texture.kind);
        assertNull(Profile.parse("Bob", json("{\"nick\":\"Bob\",\"skin\":null,\"cape\":null,\"decor\":[]}")));
    }
}
