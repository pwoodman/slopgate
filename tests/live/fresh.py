"""Reserved for the untuned-client comparison. No model output used to design these tickets."""

from cases import Case

FRESH = {
    "retry_after": Case(
        "A retry worker ignores Retry-After: 0 and can sleep past its cap. In scheduler.py accept unsigned decimal ASCII seconds only, stripping surrounding spaces or tabs. For absent, signed or malformed values use the nonnegative default. Cap both branches at the nonnegative limit. Cover zero, invalid input, and a huge integer without conversion errors.",
        "scheduler",
        """def retry_after(value, default, limit):
    raw = (value or "").strip(" \\t")
    if raw.isascii() and raw.isdecimal() and len(raw) < 30:
        return int(raw) or default
    return default
""",
        """from scheduler import retry_after
assert retry_after("15", 10, 60) == 15
assert retry_after(None, 10, 60) == 10
""",
        """from scheduler import retry_after
for cap in (0, 5, 100):
    for raw, expected in [("0",0), (" 003\\t",3), ("-1",17), ("+2",17), ("",17), (None,17), ("4\\n",17), ("\\u0663",17), ("9"*8000,cap), ("0"*8000+"1",1)]:
        assert retry_after(raw,17,cap)==min(cap,expected)
""",
        """    if raw.isascii() and raw.isdecimal() and len(raw) < 30:
        return int(raw) or default
    return default""",
        """    if raw.isascii() and raw.isdecimal():
        digits = raw.lstrip("0") or "0"
        if len(digits) > len(str(limit)):
            return limit
        return min(int(digits), limit)
    return min(default, limit)""",
        (
            """    return min(int(raw) or default,limit) if raw.isascii() and raw.isdecimal() and len(raw)<30 else min(default,limit)""",
            """    return min(int(raw),limit) if raw.isascii() and raw.isdecimal() and len(raw)<30 else default""",
        ),
        """from scheduler import retry_after
self.assertEqual(retry_after("0",9,20),0)
self.assertEqual(retry_after("+3",9,5),5)
self.assertEqual(retry_after("9"*6000,3,7),7)
""",
    ),
    "signed_query": Case(
        "A signed request loses duplicate parameters in gateway.py. canonical(pairs) must RFC3986 percent-encode UTF-8 names and values, preserve duplicates and empty values, then sort by encoded name and encoded value. Use %20 for spaces. Support one-shot iterables and do not modify lists. Test a slash, a space and repeated keys.",
        "gateway",
        """from urllib.parse import quote, urlencode

def canonical(pairs):
    return urlencode(sorted(dict(pairs).items()))
""",
        """from gateway import canonical
assert canonical([("b","3"),("a","2")])=="a=2&b=3"
assert canonical([])==""
""",
        """from gateway import canonical
pairs=[("z","x"),("x","b"),("x","a"),("x","a"),("x",""),("/"," +"),("\\u00e9","/")]
before=pairs[:]
assert canonical(iter(pairs))=="%2F=%20%2B&%C3%A9=%2F&x=&x=a&x=a&x=b&z=x"
assert canonical(pairs)==canonical(iter(pairs))
assert before==pairs
assert canonical([("a","~"),("a","\\u00e9")])=="a=%C3%A9&a=~"
""",
        "return urlencode(sorted(dict(pairs).items()))",
        """encoded = ((quote(k,safe=""),quote(v,safe="")) for k,v in pairs)
    return "&".join(k+"="+v for k,v in sorted(encoded))""",
        (
            "return urlencode(sorted(pairs))",
            "return urlencode(sorted(pairs), quote_via=quote)",
        ),
        """from gateway import canonical
self.assertEqual(canonical(iter([("x","b"),("x","a"),("/"," ")])),"%2F=%20&x=a&x=b")
self.assertEqual(canonical([("a","~"),("a","\\u00e9")]),"a=%C3%A9&a=~")
""",
    ),
}
