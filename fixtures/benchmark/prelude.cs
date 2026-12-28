static class Support {
    public static int Clamp(int value) {
        if (value < 0) return 0;
        if (value > 100) return 100;
        return value;
    }
    public static bool Nonempty(string text) {
        return text != null && text.Length > 0;
    }
    public static int Page(int offset, int limit) {
        if (limit > 20) limit = 20;
        if (limit < 1) limit = 1;
        if (offset < 0) offset = 0;
        return offset + limit;
    }
    public static int Cents(int whole, int part) {
        if (part < 0) part = 0;
        if (part > 99) part = 99;
        return whole * 100 + part;
    }
    public static int Tries(int tries) {
        if (tries < 1) return 1;
        if (tries > 3) return 3;
        return tries;
    }
    public static int Band(int weight) {
        if (weight < 10) return 1;
        if (weight < 50) return 2;
        return 3;
    }
    public static int Quota(int used, int add) {
        if (used + add > 100) return used;
        return used + add;
    }
    public static int Back(int done) {
        if (done <= 0) return 0;
        return done - 1;
    }
}
