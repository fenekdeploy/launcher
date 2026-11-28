package to.fenek.skins.invite;

/** Requests as the launcher writes them. */
final class InviteTestRequests {
    private InviteTestRequests() {}

    static String open(long seq, String... nicks) {
        return request(seq, true, false, false, nicks);
    }

    static String close(long seq) {
        return request(seq, false, false, false);
    }

    static String request(long seq, boolean open, boolean save, boolean hold, String... nicks) {
        StringBuilder list = new StringBuilder("[");
        for (int i = 0; i < nicks.length; i++) {
            list.append(i == 0 ? "" : ",").append('"').append(nicks[i]).append('"');
        }
        return "{\"v\":1,\"seq\":" + seq + ",\"folder\":\"New World\",\"save\":" + save + ",\"hold\":" + hold
                + ",\"open\":" + open + ",\"nicks\":" + list + "]"
                + (open ? ",\"key\":\"" + Marks.KEY_HEX + "\"" : "") + "}";
    }
}
