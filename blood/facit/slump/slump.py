"""Slumpar filterregler, adresser och sidor och jämför svaren från Rust och Blood.

    python slump.py [--fro N] [--omgangar N] [--sekunder N]

Vid en skillnad skalas listan ned till de regler som behövs för att visa den, och
allt sparas i en egen mapp under arbete/. Programmet avslutas med kod 1.
"""
import argparse, itertools, pathlib, random, re, shutil, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor

ROT = pathlib.Path(__file__).resolve().parents[2]
RUST = ROT / "facit/rust/target/release/norr-facit.exe"
BLOOD = ROT / "bench/arbete/motor/facit-blood.exe"
SUFFIX = ROT / "norr/data/public_suffix_list.txt"
ARBETE = ROT / "bench/arbete/slump"

VARDAR = ("example.com ads.example.com www.example.com cdn.ads.example.com t.co a.t.co x.y.co.uk y.co.uk co.uk "
          "user.github.io github.io com se ad.se räksmörgås.se xn--rksmrgs-5wao1o.se 1.2.3.4 10.0.0.1 localhost "
          "track.net sub.track.net www.city.kawasaki.jp a.kawasaki.jp b.a.kawasaki.jp ads.com adsads.com bads.com "
          "ex-ample.org a--b.org 123.com 1e5 foo.bar.baz ads tracker.ads ck www.ck x.www.ck s3.amazonaws.com").split()
BITAR = ("ads ad banner track pixel img js php a b x 1 12 / / / . . - _ = & ? % %20 : ; , + ~ ! @ å é ü "
         "Ads BANNER ads.js /ads/ /ads. -ad- _ad_ .gif .js ?id= &utm= //  \\ ( ) [ ] { } $ '").split()
TYPER = "script image stylesheet object subdocument xmlhttprequest websocket ping font media other document popup".split()
KANDA = TYPER + ["css", "xhr", "frame", "beacon", "doc", "1p", "3p", "first-party", "third-party", "all", "important", "match-case",
                 "badfilter", "generichide", "ghide", "elemhide", "ehide", "genericblock", "inline-script", "inline-font", "popunder",
                 "strict1p", "strict3p", "okand", "csp", "cname", "empty", "mp4"]
FRAGOR = TYPER + "main_frame sub_frame imageset fetch xhr beacon csp_report object_subrequest texttrack".split()
NAMN = "ad ads banner ad-banner adBox adsbygoogle sponsored-links top-ad promo x y-1 _z å 1a".split()


def tillaten(vard):
    """Ett värdnamn med tecken utanför ASCII får inte också ha tecken som webbstandarden förbjuder.
    Blood avvisar dem, Rust-biblioteket gör det inte, och webbmotorn skickar dem aldrig. Se PORTING.md."""
    return vard if vard.isascii() and "xn--" not in vard.lower() else re.sub(r"[\x00-\x20\x7f#%/:<>?@\[\\\]^|]", "", vard)


def stada_adress(a):
    m = re.match(r"(\s*[a-zA-Z]+:[/\\]*)([^/?#\\]*)(.*)", a, re.S)
    if not m or m[2].isascii(): return a
    anv, at, vard = m[2].rpartition("@")
    vard, kolon, port = vard.partition(":")
    return m[1] + anv + at + tillaten(vard) + kolon + port + m[3]


def stada_regel(r):
    r = re.sub(r"(\|\|)([^/^*$]*)", lambda m: m[1] + tillaten(m[2]), r)
    r = re.sub(r"((?:domain|from|to|denyallow)=)([^,]*)", lambda m: m[1] + "|".join(tillaten(d) for d in m[2].split("|")), r)
    return r


class Slump:
    def __init__(self, fro, uttryck=False):
        self.r = random.Random(fro)
        self.bara_uttryck = uttryck

    def en(self, xs):
        return self.r.choice(xs)

    def ja(self, p):
        return self.r.random() < p

    def vard(self):
        v = self.en(VARDAR)
        if self.ja(.05): v = v.upper()
        if self.ja(.03): v += "."
        if self.ja(.05): v = self.en(NAMN) + "." + v
        return v

    def bit(self, n, jokrar):
        ut = ""
        for _ in range(self.r.randint(0, n)):
            ut += self.en("*^|") if jokrar and self.ja(.25) else self.en(BITAR)
        return ut

    def uttryck(self):
        delar = ["ads", "ad", r"\d+", "[a-z]+", "[0-9]{2,4}", ".*", r"\.", r"\/", "/", "banner", "(a|b)", "(?:ads|track)", "x?", r"\w", "[^a-z]",
                 r"\W", "^", "$", "https?", ":", "-", r"\-", "=", "&", "(?=a)", "(?!b)", r"\b", "[a-f0-9]", "+", "[", ")", r"\1", ".{3,}", "ADS", r"\D", r"\?"]
        return "/" + "".join(self.en(delar) for _ in range(self.r.randint(1, 6))) + "/"

    def tungt_uttryck(self):
        """Ett reguljärt uttryck med det mesta av språket, oftast giltigt."""
        def atom(djup):
            t = self.r.random()
            if t < .35: return self.en(["ads", "a", "d", "js", "/", r"\/", "track", "1", "-", "_", "=", "%", "é", "ADS", ",", "~", "&", "#", "!", "@", '"', "'", ";", "<", ">", "`"])
            if t < .55: return self.en([".", r"\d", r"\D", r"\w", r"\W", r"\s", r"\S", r"\.", r"\-", r"\?", r"\=", r"\:", r"\_", r"\~", r"\&", r"\%", r"\@", r"\#", r"\!", r"\,", r"\'", r'\"', r"\;", r"\`"])
            if t < .75: return self.en(["[a-z]", "[^a-z]", "[0-9a-f]", r"[\d_]", r"[^\w]", "[-a]", "[a-]", "[.]", "[]a]", "[^]a]", r"[\]a]", r"[\w.-]", "[A-Z]", "[/?&]", r"[\/]", "[[:alpha:]]", "[[:^digit:]]", "[^/]", "[*+?]", "[é]", "[a^]", "[$]", "[(]", "[z-a]", "[]", "[+-[]", r"[\d+-[a-z]", r"[\w-.]", r"[.-\d]", "[--a]", "[a-c-e]", r"[+-\]]", "[a-", "[&]"])  # inte [a-z&&b], se PORTING.md
            if t < .80: return self.en(["^", "$", r"\b", r"\B", r"\A", r"\z", r"\Z", r"\G"])
            if t < .97 and djup < 3:
                inne = "|".join(foljd(djup + 1) for _ in range(self.r.randint(1, 3)))
                return self.en(["(", "(?:", "(?i:", "(?P<x>", "(?<y>", "(?s:", "(?-u:", "(", "(?:"]) + inne + ")"
            return self.en([r"\x41", r"\x{61}", r"\n", r"\t", r"\u0061", r"\cA", r"\0", r"\1", r"\e", r"\q", r"\pL", r"\p{Greek}", "(?=a)", "(?!a)", "(?<=a)", "(?<!a)", "(?>a)", "(?i)", "(?-i)", "(?x)", "(?#a)", "{", "}", "]", "a{", "a{,2}", "()", "(|a)", "*", "+", "?", r"\b{start}"])  # inte \< och \>, se PORTING.md
        def foljd(djup):
            ut = ""
            for _ in range(self.r.randint(0 if djup else 1, 4)):
                ut += atom(djup) + (self.en(["*", "+", "?", "{2}", "{1,3}", "{2,}", "*?", "+?", "??", "{0}", "{1,2}?", "{3,1}", "{40}"]) if self.ja(.3) else "")
            return ut
        return "/" + foljd(0) + ("|" + foljd(0) if self.ja(.1) else "") + "/"

    def domaner(self, tecken):
        ut = []
        for _ in range(self.r.randint(1, 4)):
            v = self.vard()
            if self.ja(.1): v = v.rsplit(".", 1)[0] + ".*"
            if self.ja(.03): v = "/ads/"
            if self.ja(.03): v = ""
            ut.append(("~" if self.ja(.25) else "") + v)
        return tecken.join(ut)

    def val(self):
        t = self.r.random()
        if t < .30: s = self.en(TYPER)
        elif t < .45: s = self.en(KANDA)
        elif t < .70: return self.en(["domain", "domain", "domain", "from"]) + "=" + self.domaner("|")
        elif t < .78: return "to=" + self.domaner("|")
        elif t < .82: return self.en(["redirect", "redirect-rule", "rewrite", "removeparam", "csp", "permissions", "header", "replace"]) + self.en(["", "=", "=noopjs", "=noopjs:100", "=1x1.gif", "=utm", "=/x/", "=script-src 'none'"])
        elif t < .85: return "method=" + self.en(["get", "post", "~get", "head|post", "GET", "x", ""])
        elif t < .88: return "denyallow=" + self.domaner("|")
        elif t < .90: return "badfilter"
        elif t < .93: return "important"
        else: s = self.en(["third-party", "3p", "1p", "first-party", "match-case"])
        return ("~" if self.ja(.2) else "") + s

    def natregel(self):
        if self.ja(.06): m = self.uttryck()
        elif self.ja(.03): m = "||" + self.uttryck()
        else:
            t = self.r.random()
            if t < .5:
                m = "||" + ("*" if self.ja(.03) else "") + self.vard()
                if self.ja(.15): m = m[:self.r.randint(2, len(m))] + self.en(["", "*", "^"])
                m += self.en(["", "^", "^", "/", "*", ":", "?"]) + self.bit(3, True)
            elif t < .6: m = "|" + self.en(["http://", "https://", "https:", "http", "ws://", "wss://", "h", ""]) + self.vard() + self.bit(3, True)
            else: m = self.bit(5, True)
            if self.ja(.1): m += "|"
            if self.ja(.05): m = "*" + m
            if self.ja(.05): m += "*"
        if self.ja(.2): m = "@@" + m
        if self.ja(.45): m += "$" + ",".join(self.val() for _ in range(self.r.randint(1, 3)))
        if self.ja(.01): m += "$"
        return m

    def valjare(self):
        n = self.en(NAMN)
        t = self.r.random()
        if t < .25: s = "." + n
        elif t < .45: s = "#" + n
        elif t < .6: s = self.en(".#") + n + self.en([" > div", ":not(.x)", "[href]", ".b", ", p", "\\:x", "\\31 0", "\\", "\\{a", "é", "{", "/*"])
        elif t < .7: s = self.en([".\\31 a", "#\\64 b", ".\\d800 x", ".\\110000 x", ".\\", ".", "#", ".-", "#é"])
        elif t < .85: s = self.en(["div", "a[href^=\"http://ads\"]", "*", "[id^='ad']", "p:has(.ad)", "^script", "div:has-text(ad)", "a;b", "@x", "<p"])
        else: s = "div." + n
        if self.ja(.08): s += self.en([":remove()", ":style(top:0)", ":remove-attr(x)", ":remove-class(/x/)", ":style(x", " {remove: true;}", " {display:none}", "}"])
        return s

    def sidregel(self):
        v = "" if self.ja(.35) else self.domaner(",")
        # `,##.x` med en åtgärd tolkas som en allmän regel av Rust-biblioteket. Se PORTING.md.
        if v.strip(",") == "": v = ""
        if self.ja(.02): v = "[$path=/x]" + v
        s = self.en(["##"] * 6 + ["#@#"] * 3 + ["#?#", "#@?#", "#$#", "#%#", "#x#", "#@$#"])
        return v + s + self.en(["", "", "", " "]) + (self.en(["+js(x, 1)", "+js()", "+js(x", " +js(x)"]) if self.ja(.05) else self.valjare())

    def smal(self):
        """En nätregel som inte träffar nästan allt. Annars avgör ett par regler alla svar."""
        while True:
            r = stada_regel(self.natregel())
            m = re.sub(r"^@@", "", r).split("$")[0]
            smal = len(re.sub(r"[^0-9A-Za-zåéü%]", "", m)) >= 4 and not re.fullmatch(r"\|*(https?|wss?)?[:/*^|]*", m)
            if smal or self.ja(.004): return r

    def regel(self):
        if self.bara_uttryck:
            return self.en(["", "", "@@"]) + self.tungt_uttryck() + self.en(["", "", "", "$match-case", "$domain=t.co", "$script"])
        t = self.r.random()
        if t < .02: return self.en(["", "!", "! x", "# x", "#", "[Adblock Plus 2.0]", "127.0.0.1 ads.com", "a$$b", "$$script[x]", "~", "\u00a0/ads.js\u00a0", "/ads/1\u000b"])
        if t < .021: return self.en(["ad", "||", "|", "@@", "@@||", "*", "^", "$script", "||$script", "|||", "//", "/*/", "/a/$"])
        if t < .04: return "@@" + self.en(["||", "|https://", ""]) + self.vard() + self.en(["^", "", "/"]) + "$" + self.en(["generichide", "ghide", "ghide,domain=" + self.vard(), "ghide,~third-party", "generichide,document", "ghide,3p"])
        r = self.smal() if t < .75 else self.sidregel()
        return self.en(["", "", "", " ", "\t"]) + r + self.en(["", "", "", " ", "\r"])

    def adress(self):
        t = self.r.random()
        if t < .02: return self.en(["", "x", "about:blank", "data:text/html,ads", "blob:https://example.com/1", "file:///c:/ads.js", "https://", "https:///ads", "http://?ads", "javascript:ads", "https:/example.com/ads", "https:example.com/ads", "ws:t.co", "ftp://ads.com/ads", "gopher://ads.com/", "chrome-extension://ads/ads.js"])
        s = self.en(["https"] * 8 + ["http"] * 3 + ["ws", "wss", "HTTPS", "ftp"]) + "://"
        if self.ja(.03): s += self.en(["user@", "u:p@", ":@", "a:b@c@", "å:é@", "@"])
        s += self.vard()
        if self.ja(.06): s += self.en([":80", ":", ":8080", ":ads"])
        if self.ja(.95): s += self.en(["/", "/", "/", "/", "?", "#", "\\"]) + self.bit(7, False)
        if self.ja(.02): s = " " + s + self.en([" ", "\x01"])
        return s.replace("\t", "").replace("\n", "")

    def traff(self, regel):
        """En adress som regeln kan träffa."""
        m = re.sub(r"^\s*(@@)?", "", regel).split("$")[0].split("#")[0].strip()
        if re.fullmatch(r"/.*/", m): m = re.sub(r"\\(.)|[\[\](){}^$?+*|]", lambda x: x[1] or "", m)
        if m.startswith("||"): m = self.en(["https://", "http://", "https://www.", "https://x.", "wss://"]) + m[2:]
        elif not m.startswith("|"): m = "https://" + self.vard() + self.en(["/", "/x", "/?"]) + m
        m = m.strip("|")
        m = re.sub(r"\^", lambda _: self.en("//?:&="), m)
        m = re.sub(r"\*", lambda _: self.bit(2, False), m)
        if self.ja(.2): m = m.upper() if self.ja(.3) else m.lower()
        if self.ja(.4): m += self.bit(3, False)
        return re.sub(r"[\t\r\n]", "", m)

    def fall(self, regler):
        r = self.en(regler)
        a = self.traff(r) if self.ja(.6) else self.adress()
        k = self.adress()
        if "domain=" in r and self.ja(.7):
            k = "https://" + self.en(["", "", "www."]) + self.en(re.split(r"[|,]", r.split("domain=")[1])).lstrip("~").replace(".*", ".com") + "/"
        elif self.ja(.2): k = a
        return f"{stada_adress(a)}\t{stada_adress(k)}\t{self.en(FRAGOR)}".replace("\r", "")

    def sida(self):
        namn = " ".join(self.en(".#") + self.en(NAMN + ["ad:x", "10", "dnk", "ab"]) for _ in range(self.r.randint(0, 5)))
        return stada_adress(self.adress()) + "\t" + namn


def skriv(p, rader):
    p.write_bytes("\n".join(rader).encode() + b"\n")


def kor(*a):
    p = subprocess.run([str(x) for x in a], capture_output=True, timeout=120)
    return p.returncode, (p.stdout + p.stderr).decode("utf-8", "replace")


FORBJUDNA = set(b"\0\t\n\r #/:<>?@[\\]^|%\x7f")


def medveten(rust, blood):
    """Medveten avvikelse 1 i PORTING.md: ett värdnamn som kräver punycode och samtidigt har tecken
    som inte får finnas i ett värdnamn. Rust godtar det, Blood vägrar. Webbmotorn skickar aldrig
    sådana adresser."""
    f = (rust or b"").split(b"\t")
    return blood == b"-" and len(f) > 2 and b"xn--" in f[2] and any(c in FORBJUDNA for c in f[2])


def jamfor(mapp, regler, adresser, sidor):
    """Svaren som skiljer, som (slag, radnummer), eller en krasch."""
    mapp.mkdir(parents=True, exist_ok=True)
    skriv(mapp / "lista.txt", regler)
    kod, ut = kor(BLOOD, "bygg", SUFFIX, mapp / "filter.norr", mapp / "lista.txt")
    if kod: return [("bygg", -1, ut)]
    olika = []
    kanda = set()
    for slag, namn, rader in (("tolka", "adresser.txt", adresser), ("svar", "adresser.txt", adresser), ("sidsvar", "sidor.txt", sidor)):
        if not rader: continue
        skriv(mapp / namn, rader)
        listor = [] if slag == "tolka" else [mapp / "lista.txt"]
        k1, u1 = kor(RUST, slag, mapp / namn, mapp / (slag + "-rust.txt"), *listor)
        k2, u2 = kor(BLOOD, slag, mapp / "filter.norr", mapp / namn, mapp / (slag + "-blood.txt"))
        if k1 or k2:
            olika.append((slag, -1, f"kod {k1}/{k2}: {(u1 if k1 else u2)[-1500:]}"))
            continue
        a = (mapp / (slag + "-rust.txt")).read_bytes().split(b"\n")
        b = (mapp / (slag + "-blood.txt")).read_bytes().split(b"\n")
        par = list(itertools.zip_longest(a, b))
        if slag == "tolka": kanda = {i for i, (x, y) in enumerate(par) if medveten(x, y)}
        olika += [(slag, i, f"rust {x!r} blood {y!r}") for i, (x, y) in enumerate(par) if x != y and not (slag != "sidsvar" and i in kanda)]
        if slag == "tolka" and not u2.startswith("0 "): olika.append((slag, -1, u2))
    return olika


def krymp(mapp, regler, slag, rad):
    """Tar bort regler så länge skillnaden finns kvar."""
    a, s = ([], [rad]) if slag == "sidsvar" else ([rad], [])
    skiljer = lambda rs: any(o[0] in (slag, "bygg") for o in jamfor(mapp / "krymp", rs, a, s))
    if not skiljer(regler): return regler
    bit = max(1, len(regler) // 2)
    while True:
        i = 0
        while i < len(regler):
            kvar = regler[:i] + regler[i + bit:]
            if kvar and skiljer(kvar): regler = kvar
            else: i += bit
        if bit == 1: return regler
        bit //= 2


def omgang(fro, uttryck=False):
    s = Slump(fro, uttryck)
    regler = [s.regel() for _ in range(s.en([1, 1, 2, 3] if uttryck else [5, 40, 200, 800]))]
    adresser = [s.fall(regler) for _ in range(1500)]
    sidor = [s.sida() for _ in range(300)]
    mapp = ARBETE / f"fro{fro}"
    olika = jamfor(mapp, regler, adresser, sidor)
    traffar = (mapp / "svar-rust.txt").read_bytes().count(b"1") if (mapp / "svar-rust.txt").exists() else 0
    return fro, regler, adresser, sidor, olika, traffar


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    p = argparse.ArgumentParser()
    p.add_argument("--fro", type=int, default=1)
    p.add_argument("--omgangar", type=int, default=200)
    p.add_argument("--sekunder", type=float, default=55)
    p.add_argument("--samtidigt", type=int, default=2)
    p.add_argument("--fel", type=int, default=5, help="sluta efter så många listor med skillnader")
    p.add_argument("--uttryck", action="store_true", help="bara reguljära uttryck, i korta listor")
    a = p.parse_args()
    slut = time.time() + a.sekunder
    n = fel = stopp = svar = 0
    with ThreadPoolExecutor(a.samtidigt) as pool:
        fro = a.fro
        while fro < a.fro + a.omgangar and time.time() < slut and fel < a.fel:
            for f, regler, adresser, sidor, olika, traffar in pool.map(lambda f: omgang(f, a.uttryck), range(fro, min(fro + 2 * a.samtidigt, a.fro + a.omgangar))):
                n += 1; stopp += traffar; svar += len(adresser)
                if olika:
                    fel += 1
                    slag, i, text = olika[0]
                    print(f"SKILLNAD frö {f}: {len(olika)} st, första: {slag} rad {i + 1} {text}")
                    if i >= 0:
                        rad = (sidor if slag == "sidsvar" else adresser)[i]
                        print("   indata:", repr(rad))
                        if slag != "tolka":
                            for r in krymp(ARBETE / f"fro{f}", regler, slag, rad): print("   regel: ", repr(r))
                else:
                    shutil.rmtree(ARBETE / f"fro{f}", ignore_errors=True)
            fro += 2 * a.samtidigt
    print(f"{n} listor, {svar} adresser ({stopp} stoppas), {fel} listor med skillnader")
    sys.exit(1 if fel else 0)


if __name__ == "__main__":
    main()
