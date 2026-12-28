class Support {
    static int supportClamp(int value) {
        if (value < 0) return 0;
        if (value > 100) return 100;
        return value;
    }
    static boolean supportNonempty(String text) {
        return text != null && !text.isEmpty();
    }
    static int supportPage(int offset, int limit) {
        if (limit > 20) limit = 20;
        if (limit < 1) limit = 1;
        if (offset < 0) offset = 0;
        return offset + limit;
    }
    static int supportCents(int whole, int part) {
        if (part < 0) part = 0;
        if (part > 99) part = 99;
        return whole * 100 + part;
    }
    static int supportTries(int tries) {
        if (tries < 1) return 1;
        if (tries > 3) return 3;
        return tries;
    }
    static int supportBand(int weight) {
        if (weight < 10) return 1;
        if (weight < 50) return 2;
        return 3;
    }
    static int supportQuota(int used, int add) {
        if (used + add > 100) return used;
        return used + add;
    }
    static int supportBack(int done) {
        if (done <= 0) return 0;
        return done - 1;
    }
}
