"""Slumpade frågor om skriptsystemet. Används av profil.py --skript."""
import json

BITAR = ["div", "p", "a", "h1", "åäö", "_x", "日本", "-", "--", "x-y", "1", "*", "#a", "#1", "#-a", "#-1", "#--", "#å", ".b", ".b-c", ".1", "#", ".", "[href]", "[id]", "[id=a]", "[id=1]", '[id="1"]', "[ id=a]",
         "[id = a ]", "[id ]", "[name='q']", '[name="q]', "[name=q", '[title="a<b"]', "[title='\\']", "[value=x]", "[data-x]", "[data-]", "[data-ö='1']", "[data--=a]", "[aria-label=\"Sök på sidan\"]", "[role=]", "[href=x]", "[href]]",
         ":nth-of-type(1)", ":nth-child(+3)", ":nth-child(0)", ":nth-child(1000000)", ":nth-child(1000001)", ":nth-child(99999999999999999999)", ":nth-child(-1)", ":nth-child( 1)", ":nth-child(", ":nth-child()", ":hover", ":has(a)", ":not(", "\\76", "{}", "²", "٣", "ß", "🦊", "\u0301", "ⅷ"]
MELLAN = [" ", " ", ">", " > ", "  ", " >", "> ", "", "", ",", ", ", "+", "~", ">>", "\t", "\u00a0", " \u2003", " \u00a0> "]
ORD = ["Visa fler", "sort", "123:show", "Sök på sidan", "Skriv här…", "results", "", " ", " x", "x ", "a\tb", "a\u00a0", "#", "# b", "#open", "x" * 160, "å" * 160, "x" * 161, "\u0085", "a\u200b", "search[]", "\u3000a", "a\x7fb"]
SAJTER = ["https://example.test", "https://Example.TEST:443/a?q=1", "http://[::1]:8000/home", "http://example.test", "https://sub.example.test", "https://example.test:444", "file:///test", "about:blank", "https://norr.invalid/",
          "https://panel.invalid./", "https://norr.internal/", "https://invalid", "https://xinvalid/", "https://user:pass@example.test", "https://u@example.test", "https://example.\ntest", "https://räksmörgås.se/å", "https://example.test.", "https://1.2.3.4:8080", "https://0x7f.1", "x", "", " https://example.test ", "view-source:https://a.se"]
SLAG = ["wait", "click", "hide", "highlight", "scroll", "focus", "fill", "select", "eval", "", "Click", "inspect"]
SATT = ["css", "css", "css", "id", "button", "label", "name", "placeholder", "testid", "xpath", ""]


def valjare(s):
    n = s.en([1, 1, 1, 2, 2, 3, 4, 8])
    t = "".join(s.en(BITAR[:11] if s.kanske(0.5) else BITAR) + (s.en(MELLAN) if i < n - 1 or s.kanske(0.05) else "") for i in range(n))
    if s.kanske(0.02):
        t = " > ".join(["a"] * s.en([31, 32, 33]))
    if s.kanske(0.02):
        t = "a" * s.en([511, 512, 513])
    if s.kanske(0.05):
        t = s.en([" ", "\n", "\u00a0"]) + t + s.en(["", " "])
    return s.stor(t)


def steg(s):
    slag = s.en(SLAG[:8] if s.kanske(0.9) else SLAG)
    if s.kanske(0.2):
        d = {"kind": "wait", "value": s.en(["50", "49", "5000", "5001", "+500", " 500", "0500", "x", "", "99999999999", "4294967346"])}
        if s.kanske(0.15):
            d[s.en(["by", "optional", "timeout"])] = s.en(["css", "id", True, False, 0, 50, None])
        return d
    satt = s.en(SATT[:9] if s.kanske(0.9) else SATT)
    mal = s.en(["#go", "main > p", "a[href]"]) if satt == "css" and s.kanske(0.7) else valjare(s) if satt == "css" else s.en(ORD[:6] if s.kanske(0.7) else ORD)
    d = {"kind": slag, "by": satt, "selector": mal}
    if slag in ("fill", "select") or s.kanske(0.05):
        d["value"] = s.en(["Nyast", "Senaste först", "\"); alert('x') //\n", "x\0y", "", " a", "x" * 256, "x" * 257, "å" * 2000, "å" * 2001, "🦊\u2028\x7f\x1b", "\\u0041"])
    if s.kanske(0.3):
        d["timeout"] = s.en([0, 1000, 10000, 10001, None, -1, 1.5, "5", 2**32])
    if s.kanske(0.3):
        d["optional"] = s.en([True, False, None, 1])
    if s.kanske(0.03):
        d["onClick"] = "x"
    if s.kanske(0.03):
        del d[s.en(list(d))]
    return d


def recept(s):
    d = {"id": s.en(["test-1", "a", "A_b-9"]) if s.kanske(0.9) else s.en(["", "å", "a b", "x" * 64, "x" * 65]), "name": s.en(["Visa rubrik", "å" * 80, " x "]) if s.kanske(0.9) else s.en(["", " ", "å" * 81, "a\nb", "\u00a0", "\u0085x"]),
         "origin": "https://example.test" if s.kanske(0.85) else s.en(SAJTER)}
    if s.kanske(0.3):
        d["code"] = s.en(["for (let i=0; i<10; i++) log(i);", "log('å 🦊 </script>\\n')\n", "", " \u00a0\n", "x\0", "x" * 131072, "x" * 131073, None, 5])
    if s.kanske(0.75 if "code" not in d else 0.1):
        d["steps"] = [steg(s) for _ in range(s.en([0, 1, 1, 1, 2, 2, 3, 30, 31]))]
    if s.kanske(0.02):
        d["extra"] = 1
    return d


def skript_text(s, d):
    t = json.dumps(d, ensure_ascii=s.kanske(0.3))
    if s.kanske(0.03):
        t = s.en([t[:-1], t + "x", t + " \n", "[" + t + "]", "null", "", "\ufeff" + t, t.replace('"id"', '"id": "x", "id"', 1)])
    return t


def varde(s, djup=0):
    r = s.r.random()
    if djup < 4 and r < 0.35:
        return {k: varde(s, djup + 1) for k in sorted(s.en(["a", "b", "title", "å", "values", ""]) for _ in range(s.r.randint(0, 3)))}
    if djup < 4 and r < 0.5:
        return [varde(s, djup + 1) for _ in range(s.r.randint(0, 3))]
    return s.en([None, True, False, 0, 1, -5, 2**53, "", "text", "å 🦊\u2028", "\"\\\n\x01</script>", "x" * 50])


def fraga(s):
    op = s.en("origin target target target target file_name recipe recipe recipe recipes call call call pick reply reply".split())
    q = {"op": op}
    if op == "origin":
        q["text"] = s.en(SAJTER) if s.kanske(0.6) else s.adress()
    elif op == "target":
        q["by"] = s.en(SATT)
        q["text"] = valjare(s) if q["by"] == "css" else s.stor(s.en(ORD))
    elif op == "file_name":
        q["text"] = s.stor("".join(s.en(["a", "å", "..", "\\", "/", ":", "*?", "|", "<>", '"', " ", ".csv", ".JSON", ".exe", ".md", ".txt", "CON", "\u202e", "x" * 60, "🦊" * 30]) for _ in range(s.r.randint(0, 5))))
    elif op == "recipe":
        q |= {"text": skript_text(s, recept(s)), "site": "https://example.test/sida" if s.kanske(0.8) else s.en(SAJTER), "token": s.en(["t", 'a"b', "å\\"])}
    elif op == "recipes":
        alla = [recept(s) if s.kanske(0.3) else {"id": f"r{i}", "name": "x", "origin": "https://a.se", "code": "1"} for i in range(s.en([0, 1, 2, 3, 100, 101]))]
        q["text"] = json.dumps(alla)
    elif op == "call":
        namn = s.en("title remove poll overlay one all table click highlight scroll fill select eval".split())
        lista = s.en(["#a", "h1, h2", "a,,b", "", ",", "a , b", "#a,"]) if s.kanske(0.5) else ",".join(valjare(s) for _ in range(s.en([1, 1, 2])))
        args = [] if namn in ("title", "remove", "poll") else [varde(s)] if namn == "overlay" else [lista] + ([s.en(["x", "å" * 4096, "å" * 4097, "\"); x('"])] if namn in ("fill", "select") else [])
        if s.kanske(0.1):
            args = s.en([args + ["x"], args[1:], {}, None, "x", [1], [[]], [{"a": "x" * 97000}], [{"a": "x" * 98000}], [{"a": "x" * 98400}]])
        q |= {"site": s.en(["https://example.test", 'x"y']), "token": s.en(["t", "å"]), "name": namn, "args": args}
    elif op == "pick":
        q |= {"site": s.en(SAJTER), "token": "t", "name": s.en(SLAG)}
    else:
        d = {"ok": s.en([True, True, True, False, False, 1, None]), "value": varde(s), "error": s.en(["Fel", "", "å" * 511 + "🦊🦊", None, 5])}
        for k in list(d):
            if s.kanske(0.1):
                del d[k]
        t = json.dumps(d, ensure_ascii=s.kanske(0.5))
        q["text"] = s.en([t[:-1], "null", "[]", "5", "", t + "x", " " * 262145, '{"ok":true,"value":"' + "x" * 262122 + '"}', '{"ok":true,"value":"' + "x" * 262123 + '"}', '{"ok":false,"ok":true,"value":1,"value":2}', "[" * 200, '{"ok":true,"value":' + "[" * 120 + "]" * 120 + "}", '{"ok":true,"value":"\\ud800"}']) if s.kanske(0.15) else t
    return q
