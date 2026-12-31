"""Jämför profildelen i Blood med Norrs egen Rust-kod på slumpade och utvalda indata.

    python profil.py RUST.exe BLOOD.exe MAPP [--fro N] [--antal N] [--visa N] [--skript]

Varje fråga är en rad JSON. Båda programmen svarar på samma fil, och svaren jämförs som JSON.
Med `--spara FIL` skrivs frågorna med Rust-svaren till en fil som kan läggas i repot.
"""
import argparse, collections, json, pathlib, random, shutil, subprocess, sys

import skript

ORD = "norr svt SVT nyheter väder Åre 日本 ad banner login 5 a b c x1 _ - -- å é ß İ ı ς Σ ﬁ 🦊 ok".split()
VAERDAR = """svt.se www.svt.se example.com EXAMPLE.Com a.b.c.example.co.uk localhost LOCALHOST foo.localhost
127.0.0.1 127.1 10.0.0.1 192.168.1.1 172.16.0.1 172.32.0.1 169.254.1.1 8.8.8.8 0x7f.1 1.2.3 256.1.1.1 1.2.3.4.5
[::1] [fe80::1] [fc00::1] [2001:db8::1] [::ffff:127.0.0.1] [::] [1:2:3:4:5:6:7:8] [fdff:1::] [zz] [::1
åäö.se räksmörgås.se xn--rksmrgs-5wao1o.se 例え.jp faß.de a_b.com -a.com a-.com a..b .a.com a. a.. norr.invalid
norr.invalid. user@svt.se svt.se:80 svt.se:443 svt.se:8080 svt.se: svt.se:99999 svt.se:abc a%41.com a%2fb.com
a.com%20 1 0 a xn--a xn--80ak6aa92e.com www.example.com. aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.se""".split()
SCHEMAN = ["https://", "http://", "HTTPS://", "hTTp://", "", "", "", "//", "ftp://", "file:///", "javascript:", "data:", "mailto:",
           "view-source:https://", "view-source:", "norr://", "https:/", "https:", "http:\\\\", "about:", "https:///", "x+y.z-1:"]
STIGAR = ["", "/", "/a", "/a/../b", "/./a//b", "/å ä", "/%7Ea", "/a?b=c", "?q=1", "#x", "/a?b#c", "/?password=1", "/?PassWord=x&y=2",
          "/?a=1&access%5Ftoken=z", "/?pwd", "/?p%77d=1", "/?x=password", "/a b", "/\"<>`{}|^", "\\a\\b", "/a;b=1", "/%zz%", "/🦊", "/a?å=ö&'\"<>", "/a#å`<>"]
SIDOR = ["installningar", "bokmarken", "historik", "hamtat", "losenord", "skydd", "inkognito", "skript", "om", "okänd", ""]
STYR = ["\t", "\n", "\x00", "\x7f", "\x85", "\u00a0", "\u2003", "\u200b", "\u3000", "\ufeff", " ", "  ", "\r\n"]


class Slump:
    def __init__(s, fro):
        s.r = random.Random(fro)

    def en(s, lista):
        return s.r.choice(lista)

    def kanske(s, p):
        return s.r.random() < p

    def text(s, mest=4):
        ord_ = [s.en(ORD) for _ in range(s.r.randint(0, mest))]
        t = s.en([" ", " ", "", "-", ", "]).join(ord_)
        return s.stor(t)

    def stor(s, t):
        """Lägger ibland in blanktecken, styrtecken eller ett slumpat tecken."""
        if s.kanske(0.15):
            i = s.r.randint(0, len(t))
            t = t[:i] + s.en(STYR) + t[i:]
        if s.kanske(0.05):
            i = s.r.randint(0, len(t))
            t = t[:i] + chr(s.r.choice([s.r.randint(32, 126), s.r.randint(0xA0, 0x24F), s.r.randint(0x370, 0x3FF), s.r.randint(0x3040, 0x30FF)])) + t[i:]
        return t

    def adress(s):
        if s.kanske(0.1):
            return s.en(["norr://", "https://norr.invalid/", "NORR://"]) + s.en(SIDOR) + s.en(["", "#a", "/x", "?q", "#", "#a#b"])
        return s.stor(s.en(SCHEMAN) + s.en(VAERDAR) + s.en(STIGAR))

    def webb(s):
        """En adress som oftast går att öppna."""
        if s.kanske(0.15):
            return s.adress()
        return s.en(["https://", "https://", "http://"]) + s.en(["svt.se", "www.svt.se", "a.se", "b.se", "example.com", "väder.se", "docs.a.se", "nyheter.example.com"]) + s.en(
            ["", "/", "/a", "/b?x=1", "/nyheter", "/login?pwd=1", "/Väder/idag", "/a-b_c.html"])

    def titel(s):
        t = s.text(5)
        return t * s.en([1] * 12 + [40, 300]) if t else t

    def mapp(s):
        return s.en(["", "", "", "Nyheter", "Nyheter ", "Jobb / A", "å" * 41, "å" * 90, "a\tb", s.text(2)])

    def bokmarke(s):
        return {"title": s.titel(), "url": s.webb(), "folder": s.mapp()}

    def installningar(s):
        d = {}
        for namn, val in {
            "exceptions": [[], ["svt.se"], ["SVT.se", "svt.se", "a b", "x/y", "[::1]", "1.2.3.4", "0x7f.1", "å.se", "a.", "-a.se", "a:80", "%41.se", ""]],
            "blocked": [0, 5, 2**40], "sleep_tabs": [True, False], "search_engine": ["google", "custom", "okänd", ""],
            "search_custom": ["", "https://x.se/?q=%s", "https://%s.se/", "x"], "home_url": ["", "https://svt.se/", "svt.se", "https://u@a.se/"],
            "startup": ["home", "pages", "start", "restore", "x"], "startup_pages": [[], ["svt.se", "https://svt.se/", "norr://om", "a.se"], ["x y"], [f"{i}a.se" for i in range(25)]],
            "start_page": [{}, {"background": "moon"}, {"background": "#12Fa9z"}, {"background": "#12Fa90", "shortcuts": [{"title": " a ", "url": "a.se"}]},
                           {"shortcuts": None, "show_logo": False}, {"shortcuts": [{"title": "", "url": "a.se"}]}, {"shortcuts": [{"title": "x", "url": "a.se"}] * 2}, {"shortcuts": []}],
            "accent": ["#AD9AFF", "#abcdef", "röd", "#12345", ""], "language": ["sv", "en", "fi"], "ui_theme": ["dark", "light", "x"],
            "default_zoom": [100, 10, 1000], "sleep_after": [30, 1, 99999], "discard_after": [0, 60, 99999], "blocked_permissions": [[], ["camera"]],
            "window": [None, [1, 2, 3, 4, 0]], "okänd nyckel": [1], "tab_layout_initialized": [True],
        }.items():
            if s.kanske(0.3):
                d[namn] = s.en(val)
        if s.kanske(0.04):
            d[s.en(["blocked", "language", "sleep_tabs", "exceptions"])] = s.en([-1, "x", 1.5, {}, [1]])
        return d

    def andring(s):
        flagga = [True, False, True, False, 1, "true", None]
        val = {n: flagga for n in "sleep_tabs discard_pressure auto_accept_cookies bookmark_bar suggestions browser_ai download_ask filter_updates filter_ublock filter_swedish vertical_tabs sidebar translucency permission_camera permission_sensors permission_x".split()}
        val |= {
            "startup": ["home", " start ", "restore", "pages", "x", 1], "color_scheme": ["auto", "light", "dark", "Dark"], "ui_theme": ["dark", "light", ""],
            "accent": ["#a1b2c3", " #A1B2C3 ", "#a1b2c", "a1b2c3", 5], "language": ["sv", "en", "de", "es", "fr", "fi"], "default_zoom": [75, 100, 101, "100", -1, 100.0, 2**33 + 100],
            "sleep_after": [30, 60, 61], "discard_after": [0, 15, 14], "search_engine": ["google", " bing ", "custom", "okänd", ""],
            "search_custom": ["https://x.se/?q=%s", " https://x.se/%s ", "https://%s.se/", "x.se/%s", "https://x.se/", "https://x.se/%s%s", "ftp://x.se/%s", "https://å.se/?q=%s#%", ""],
            "home_url": [s.adress(), "", " ", "svt.se", "norr://om", "två ord"], "download_dir": ["", "C:\\Windows", "C:\\finns inte", 3],
            "startup_pages": [[], [s.webb(), s.webb()], ["svt.se", "https://svt.se"], [1], "x", [f"a{i}.se" for i in range(21)], [None] * 21],
            "okänd": [1], "permission_": [True], "!reset": [0], "!protect": [s.webb(), s.webb()],
        }
        namn = s.en(list(val))
        return [namn, s.en(val[namn])]

    def besok(s):
        return {"title": s.titel(), "url": s.webb(), "visited": 1_790_000_000_000 - s.r.randint(0, 40) * 43_200_000, "count": s.en([0, 1, 1, 2, 3, 10, 500])}

    def chromium(s):
        def nod(djup):
            if djup < 25 and s.kanske(0.35):
                return {"type": "folder", "name": s.text(2), "children": [nod(djup + 1) for _ in range(s.r.randint(0, 3))]}
            n = {"type": s.en(["url"] * 6 + ["x", 3]), "name": s.en([s.text(3), s.text(3), 5, None]), "url": s.en([s.webb(), s.webb(), None])}
            if s.kanske(0.1):
                del n[s.en(["type", "name", "url"])]
            return n

        def djup(n):
            return {"type": "folder", "name": f"d{n}", "children": [djup(n - 1)] if n else [{"type": "url", "name": "botten", "url": "https://a.se/"}]}

        rot = {"roots": {k: {"children": [nod(0) for _ in range(s.r.randint(0, 4))]} for k in ["bookmark_bar", "other", "synced"] if s.kanske(0.8)}, "version": 1}
        if s.kanske(0.1):
            rot["roots"]["other"] = {"children": [djup(s.r.randint(17, 23))]}
        t = json.dumps(rot, ensure_ascii=s.kanske(0.5))
        r = s.r.random()
        return "\ufeff" + t if r < 0.1 else t[: s.r.randint(0, len(t))] if r < 0.2 else s.en(["{}", "[]", '{"roots":1}', '{"roots":[]}', "null", '{"roots":{"other":{"children":{}}}}', t + "x"]) if r < 0.3 else t

    def lista(s):
        rader = ["||ads.com^", "! kommentar", "[Adblock Plus 2.0]", "!#if env_chromium", "!#if env_mobile", "!#if !env_mobile", "!#if (env_chromium && !env_firefox) || false",
                 "!#if !(env_firefox)", "!#if env_chromium||true", "!#if ", "!#if", "!#else", "!#endif", "a##+js(x)", "||b.com^$redirect=noop", "", "  ", "##.x", "!#include sub.txt", "å"]
        t = s.en(["", "\ufeff", " \n", "! x\n", "[Adblock]\n", "<html>\n"])
        for _ in range(s.r.randint(0, 40)):
            t += s.en(rader) + s.en(["\n"] * 6 + ["\r\n", "\r", "\n\n"])
        return t

    def fraga(s):
        op = s.en(["resolve"] * 5 + ["web_url"] * 3 + "host display template restorable restorable settings settings bookmarks bookmarks chromium history suggest suggest private start_tabs list".split())
        q = {"op": op}
        if op in ("resolve", "web_url", "host", "restorable", "display"):
            q["text"] = s.adress() if s.kanske(0.8) else s.text()
            if op == "resolve":
                q["engine"] = s.en(["https://duckduckgo.com/?q=%s", "", "https://x.se/%s/%s"])
        elif op == "template":
            q["text"] = s.stor(s.en(SCHEMAN[:5]) + s.en(VAERDAR + ["%s.se", "a%s"]) + s.en(["", "/", "/?q="]) + s.en(["%s", "%s", "%s", "", "%s%s"]) + s.en(["", "x" * 2050]))
        elif op == "settings":
            q |= {"start": s.installningar(), "set": [s.andring() for _ in range(s.r.randint(0, 6))], "pages": [s.webb() for _ in range(3)]}
        elif op == "bookmarks":
            steg = []
            for _ in range(s.r.randint(0, 6)):
                gor = s.en(["toggle", "put", "put", "import", "is"])
                steg.append({"do": gor, "url": s.webb(), "title": s.titel(), "folder": s.mapp(), "at": s.en([None, None, 0, 1, 2, 9]), "items": [s.bokmarke() for _ in range(s.r.randint(0, 4))]})
            q |= {"start": [s.bokmarke() for _ in range(s.r.randint(0, 6))], "do": steg}
        elif op == "chromium":
            q["text"] = s.chromium()
        elif op == "history":
            q["do"] = [[s.webb(), s.titel()] for _ in range(s.r.randint(0, 12))]
        elif op == "suggest":
            q |= {"text": s.stor(s.en(["", "s", "sv", "svt", "SVT.se", "https://svt", "www.sv", "a", "nyheter väder", "väd", "exam", "example.com/", "docs.a", "/", ".", "a.se/a", "İ", "å", "b x", s.text(2)])),
                  "visits": [s.besok() for _ in range(s.r.randint(0, 12))], "bookmarks": [s.bokmarke() for _ in range(s.r.randint(0, 5))], "now": 1_790_000_000_000}
        elif op == "private":
            q |= {"do": [[s.en(["add", "add", "remove", "covers", "covers"]), s.en([s.webb(), "svt.se", "example.com", "a.se", "se", "SVT.SE/x", "https:svt.se", "1.2.3.4", "[::1]", "å.se", "view-source:https://svt.se/", "a%.se", "u@a.se", s.adress()])] for _ in range(s.r.randint(0, 10))]}
            if s.kanske(0.3):
                q["file"] = s.en(['{"domains":["svt.se","a.se","a.se"]}', '{"domains":["SVT.se"]}', '{"domains":[]}', "x", '{"domains":["a.se"],"x":1}', "{}", ""])
        elif op == "start_tabs":
            d = s.installningar()
            for k in ("blocked", "language", "sleep_tabs", "exceptions"):
                d.pop(k, None)
            q |= {"settings": d, "pinned": [{"url": s.en(["https://svt.se/", "https://a.se/", s.webb()]), "title": "t"} for _ in range(s.r.randint(0, 3))]}
        else:
            q["text"] = s.lista()
        return q


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    p = argparse.ArgumentParser()
    p.add_argument("rust"), p.add_argument("blood"), p.add_argument("mapp")
    p.add_argument("--fro", type=int, default=1), p.add_argument("--antal", type=int, default=20000), p.add_argument("--visa", type=int, default=12)
    p.add_argument("--spara"), p.add_argument("--skript", action="store_true", help="frågor om skriptsystemet i stället")
    a = p.parse_args()
    mapp = pathlib.Path(a.mapp).resolve()
    mapp.mkdir(parents=True, exist_ok=True)
    s = Slump(a.fro)
    fragor = [skript.fraga(s) if a.skript else s.fraga() for _ in range(a.antal)]
    shutil.copytree(pathlib.Path(__file__).resolve().parents[3] / "assets", mapp / "assets", dirs_exist_ok=True)
    fil = mapp / "fragor.jsonl"
    fil.write_text("".join(json.dumps(q, ensure_ascii=False) + "\n" for q in fragor), encoding="utf-8", newline="\n")
    svar = []
    for namn, exe in (("rust", a.rust), ("blood", a.blood)):
        ut = mapp / f"{namn}.jsonl"
        ut.unlink(missing_ok=True)
        r = subprocess.run([str(pathlib.Path(exe).resolve()), str(fil), str(ut)], capture_output=True, text=True, encoding="utf-8", errors="replace", cwd=mapp, timeout=120)
        if r.returncode:
            sys.exit(f"{namn} slutade med {r.returncode}: {r.stderr[-800:]}")
        svar.append([json.loads(rad) for rad in ut.read_text(encoding="utf-8").split("\n")[:-1]])
    rust, blood = svar
    assert len(rust) == len(blood) == len(fragor)
    antal, fel = collections.Counter(q["op"] for q in fragor), collections.Counter()
    visade = 0
    for q, r, b in zip(fragor, rust, blood):
        if json.dumps(r, sort_keys=True) != json.dumps(b, sort_keys=True):
            fel[q["op"]] += 1
            if visade < a.visa and fel[q["op"]] <= 4:
                visade += 1
                print("---", json.dumps(q, ensure_ascii=False)[:700])
                if isinstance(r, dict) and isinstance(b, dict):
                    for k in r:
                        if r[k] != b.get(k):
                            print(f"  {k}\n    rust  {json.dumps(r[k], ensure_ascii=False)[:500]}\n    blood {json.dumps(b.get(k), ensure_ascii=False)[:500]}")
                else:
                    print("  rust ", json.dumps(r, ensure_ascii=False)[:400], "\n  blood", json.dumps(b, ensure_ascii=False)[:400])
    print("  ".join(f"{op}:{antal[op] - fel[op]}/{antal[op]}" for op in sorted(antal)))
    print(f"{len(fragor)} frågor, {sum(fel.values())} skillnader")
    if a.spara:
        rader = [json.dumps({"fraga": q, "svar": r}, ensure_ascii=False) + "\n" for q, r in zip(fragor, rust)]
        pathlib.Path(a.spara).write_text("".join(rad for rad in rader if len(rad) < 6000), encoding="utf-8", newline="\n")
    sys.exit(1 if fel else 0)


main()
