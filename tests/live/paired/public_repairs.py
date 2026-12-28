"""Seventy small Python repairs for the scoped OpenCode workflow.

Only public examples are supplied to the solver. Reference programs and the
remaining input grid are kept outside the project under test.
"""
from itertools import product

FAMILIES = ("Arithmetic", "Predicates", "Boundaries", "Text", "Lists", "Two sites", "Composition")
# Three evenly spaced cases per family for the live paired sample.
SAMPLE = tuple(i for i in range(70) if i % 10 in (0, 4, 8))


def populate(add):
    def case(signature, doc, bad, good, grid, seeds):
        data = list(grid)
        if not bad.startswith("if "):
            bad, good = "return " + bad, "return " + good
        add(signature, doc, bad, good, seeds, data)

    numbers = range(-9, 11)
    pairs = list(product(numbers, repeat=2))
    nonzero = list(product(numbers, range(1, 10)))
    pair = [(7, 3), (-6, 2), (0, 5), (2, 8)]
    for name, doc, bad, good in [
        ("crates", "Whole crates of size b filled by a units, rounded down even for negative adjustments.", "a % b", "a // b"),
        ("margin", "Revenue a less expenses b.", "a + b", "a - b"),
        ("rate", "Total pay for a hours at rate b.", "a - b", "a * b"),
        ("move", "Signed displacement from a to b.", "a - b", "b - a"),
        ("spill", "Unused units after grouping a in packs of b, always nonnegative.", "a * b", "a % b"),
        ("stock", "New stock when b units arrive and the starting count is a.", "a - b", "a + b"),
        ("half", "Round half the signed count a down. Ignore b.", "a // 3", "a // 2"),
        ("scale", "Multiply a by b and add one.", "a + b + 1", "a * b + 1"),
        ("shortfall", "Return the positive amount by which b exceeds a, or zero.", "min(0, b - a)", "max(0, b - a)"),
        ("bins", "Smallest multiple of b at least a.", "a // b * b", "((a + b - 1) // b) * b"),
    ]:
        case(name + "(a, b)", doc, bad, good, nonzero, pair)

    flags = list(product(numbers, [True, False]))
    seeds = [(5, False), (2, True), (3, False), (-1, True)]
    for name, doc, bad, good in [
        ("reward", "True for members or a score of at least 5.", "n >= 5 and member", "n >= 5 or member"),
        ("visitor", "True for a nonmember with a positive score.", "n > 0 or not member", "n > 0 and not member"),
        ("debt", "True if n is negative, regardless of membership.", "n >= 0", "n < 0"),
        ("screen", "True only for nonmembers with scores below 3.", "n <= 3 and not member", "n < 3 and not member"),
        ("bonus", "True if n is divisible by 3 regardless of membership.", "n % 3 != 0", "n % 3 == 0"),
        ("special", "True whenever n equals two or the user is not a member.", "n != 2 or not member", "n == 2 or not member"),
        ("regular", "True for members with score at least 2.", "n > 2 and member", "n >= 2 and member"),
        ("trial", "True for nonmembers only.", "member", "not member"),
        ("parity", "True for members with an odd score.", "n % 2 == 0 and member", "n % 2 != 0 and member"),
        ("gift", "True when membership differs from the condition n > 0.", "member == (n > 0)", "member != (n > 0)"),
    ]:
        case(name + "(n, member)", doc, bad, good, flags, seeds)

    for name, threshold, op, correct, doc in [
        ("freeze", 0, "<", "<=", "at or below zero"),
        ("restock", 4, "<=", "<", "under four"),
        ("overflow", 7, ">=", ">", "strictly over seven"),
        ("bulk", 8, ">", ">=", "at least eight"),
        ("alarm", -2, "<=", "<", "strictly below minus two"),
        ("overtime", 6, "<", ">", "strictly above six"),
        ("exact", 3, "!=", "==", "exactly three"),
        ("except_zero", 0, "==", "!=", "any nonzero reading"),
        ("ready", -1, ">", ">=", "minus one or higher"),
        ("low", 1, ">=", "<=", "one or lower"),
    ]:
        body = "if x {} " + str(threshold) + ":\n    return 9\nreturn 2"
        seed = threshold if "=" in op or "=" in correct else threshold + 1
        case(name + "(x)", "Return 9 for " + doc + " and 2 otherwise.",
             body.format(op), body.format(correct), product(range(-24, 25)),
             [(x,) for x in dict.fromkeys([seed, threshold - 1, threshold + 1, threshold, 15])][:4])

    words = ["ab/X", "B", " C ", "a/a", "m/n/o", "z ", "0", "/y", "Y/", " aa", "aB", "cD"]
    texts = list(product(sorted({a + b for a, b in product(words, repeat=2)})))
    for name, doc, bad, good in [
        ("folder", "Get the portion before the first slash.", "s.split('/')[-1]", "s.split('/')[0]"),
        ("initial", "Return the first character.", "s[-1]", "s[0]"),
        ("caps", "Return uppercase text, preserving spaces.", "s.lower()", "s.upper()"),
        ("remove_last", "Remove the last character only.", "s[1:]", "s[:-1]"),
        ("mirror", "Return all characters in reverse order.", "s[:1]", "s[::-1]"),
        ("without_first", "Remove the first character only.", "s[:-1]", "s[1:]"),
        ("canonical", "Convert to lowercase with outer whitespace removed.", "s.upper().strip()", "s.lower().strip()"),
        ("extension", "Return the lowercase final slash-delimited component.", "s.split('/')[0].lower()", "s.split('/')[-1].lower()"),
        ("slug", "Replace each space with a hyphen.", "s.replace(' ', '_')", "s.replace(' ', '-')"),
        ("clean", "Strip both ends without changing case.", "s.lstrip()", "s.strip()"),
    ]:
        case(name + "(s)", doc, bad, good, texts, [(s,) for s in (" ab/X ", "B", " m/n/o", " Zz ")])

    lists = [(list(x),) for k in range(2, 5) for x in product([-2, 0, 3], repeat=k)]
    samples = [([5, 3, 1],), ([0, 2],), ([1, 1, 3],), ([-1, 4, 6, 2],)]
    for name, doc, bad, good in [
        ("second", "Return the second observation.", "v[-1]", "v[1]"),
        ("previous", "Return the observation immediately before the last.", "v[-1]", "v[-2]"),
        ("take_one", "Return a list containing just the first item.", "v[-1:]", "v[:1]"),
        ("end_only", "Return a list containing only the final item.", "v[:1]", "v[-1:]"),
        ("interior", "Return a list excluding both endpoints.", "v[1:]", "v[1:-1]"),
        ("max_value", "Return the largest observation.", "min(v)", "max(v)"),
        ("total", "Sum all observations.", "len(v)", "sum(v)"),
        ("span", "Return largest minus smallest.", "min(v) - max(v)", "max(v) - min(v)"),
        ("ascending", "Return a new list sorted low to high.", "v[::-1]", "sorted(v)"),
        ("center", "Return the middle item, choosing the right for even lengths.", "v[0]", "v[len(v) // 2]"),
    ]:
        case(name + "(v)", doc, bad, good, lists, samples)

    for name, doc, wrong, right in [
        ("adjust", "Double n if active, otherwise add two.", ("n + 2", "n * 2"), ("n * 2", "n + 2")),
        ("direction", "Active adds four and inactive subtracts four.", ("n - 4", "n + 4"), ("n + 4", "n - 4")),
        ("rounds", "Active returns full groups of three, inactive the remainder.", ("n % 3", "n // 3"), ("n // 3", "n % 3")),
        ("offset", "Active returns 10 minus n, otherwise n minus 10.", ("n - 10", "10 - n"), ("10 - n", "n - 10")),
        ("budget", "Active subtracts 7, otherwise multiply by 5.", ("n + 7", "n - 5"), ("n - 7", "n * 5")),
        ("floor_fee", "Active pays at least 3 and inactive at most 2.", ("min(n, 3)", "max(n, 2)"), ("max(n, 3)", "min(n, 2)")),
        ("negate", "Active returns the negative of n, otherwise n itself.", ("n", "-n"), ("-n", "n")),
        ("estimate", "Active returns n squared, otherwise n cubed.", ("n + n", "n * n"), ("n * n", "n * n * n")),
        ("step", "Active adds one to n. Inactive uses integer division by two.", ("n - 1", "n % 2"), ("n + 1", "n // 2")),
        ("code", "Active returns 7 and inactive returns 4.", ("4", "7"), ("7", "4")),
    ]:
        body = "if active:\n    return {}\nreturn {}"
        case(name + "(n, active)", doc, body.format(*wrong), body.format(*right),
             flags, [(7, True), (8, False), (-4, True), (5, False)])

    for name, doc, bad, good in [
        ("difference", "Return the nonnegative gap.", "a - b", "abs(a - b)"),
        ("midpoint", "Round the average down.", "a + b // 2", "(a + b) // 2"),
        ("squares", "Return the sum of the two squares.", "a * a - b * b", "a * a + b * b"),
        ("both_positive", "True when both inputs exceed zero.", "a > 0 or b > 0", "a > 0 and b > 0"),
        ("any_zero", "True if either input equals zero.", "a == 0 and b == 0", "a == 0 or b == 0"),
        ("near", "True if inputs differ by at most three.", "abs(a - b) < 3", "abs(a - b) <= 3"),
        ("cap", "Return the smaller absolute value.", "max(abs(a), abs(b))", "min(abs(a), abs(b))"),
        ("travel", "Add the magnitudes of both components.", "abs(a + b)", "abs(a) + abs(b)"),
        ("tax", "Add a to b then multiply by three.", "a + b * 3", "(a + b) * 3"),
        ("bounded", "Return a clamped between zero and the magnitude of b.", "min(a, abs(b))", "max(0, min(a, abs(b)))"),
    ]:
        case(name + "(a, b)", doc, bad, good, pairs, [(-3, 0), (3, 5), (5, -2), (0, 0)])

