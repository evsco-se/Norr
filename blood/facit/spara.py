"""Sparar ett urval av frågor med Rust-versionens svar i `data/`, och kontrollerar Blood mot dem.

    python spara.py kontroll                 jämför Blood med det sparade facit
    python spara.py spara ADRESSER SIDOR     gör ett nytt urval med Rust-programmen

Filterlistorna är EasyList och EasyPrivacy ur projektets mapp `filters`. Bygg först:
    blood build norr.tools.facit.main -o ../bench/arbete/motor/facit-blood.exe --release
    blood build norr.tools.facit_profil.main -o ../bench/arbete/profil/facit-profil-blood.exe --release
Blood-programmen byggs i mappen `blood/norr`. Rust-programmen behövs bara för `spara`.
"""
import json, pathlib, random, shutil, subprocess, sys

HAR = pathlib.Path(__file__).resolve().parent
ROT = HAR.parent.parent
DATA = HAR / "data"
ARBETE = ROT / "blood/bench/arbete"
BLOOD, BLOOD_PROFIL = ARBETE / "motor/facit-blood.exe", ARBETE / "profil/facit-profil-blood.exe"
RUST, RUST_PROFIL = HAR / "rust/target/release/norr-facit.exe", HAR / "profil/target/release/norr-facit-profil.exe"
LISTOR = [ROT / "filters/easylist.txt", ROT / "filters/easyprivacy.txt"]
SUFFIX = ROT / "blood/norr/data/public_suffix_list.txt"


def kor(*args, **mer):
    r = subprocess.run([str(a) for a in args], capture_output=True, text=True, encoding="utf-8", **mer)
    if r.returncode: sys.exit(f"{pathlib.Path(args[0]).name} gav kod {r.returncode}: {(r.stdout + r.stderr)[-1500:]}")


def rader(fil): return fil.read_bytes().rstrip(b"\n").split(b"\n")


def spara(adresser, sidor):
    r = random.Random(1)
    DATA.mkdir(exist_ok=True)
    for fil, ut, antal in ((adresser, "adresser.txt", 3000), (sidor, "sidor.txt", 400)):
        (DATA / ut).write_bytes(b"\n".join(r.sample(rader(pathlib.Path(fil)), antal)) + b"\n")
    kor(RUST, "svar", DATA / "adresser.txt", DATA / "adresser-svar.txt", *LISTOR)
    kor(RUST, "sidsvar", DATA / "sidor.txt", DATA / "sidor-svar.txt", *LISTOR)
    for namn, mer in (("profil", []), ("skript", ["--skript"])):
        kor(sys.executable, HAR / "slump/profil.py", RUST_PROFIL, BLOOD_PROFIL, ARBETE / "profil/facit", "--antal", 500, "--fro", 7, "--spara", DATA / f"{namn}.jsonl", *mer)


def kontroll():
    ut = ARBETE / "facit"
    ut.mkdir(parents=True, exist_ok=True)
    kor(BLOOD, "bygg", SUFFIX, ut / "listor.norr", *LISTOR)
    fel = 0
    for slag, namn in (("svar", "adresser"), ("sidsvar", "sidor")):
        kor(BLOOD, slag, ut / "listor.norr", DATA / f"{namn}.txt", ut / f"{namn}.txt")
        ratt, fick, fragor = rader(DATA / f"{namn}-svar.txt"), rader(ut / f"{namn}.txt"), rader(DATA / f"{namn}.txt")
        olika = [i for i in range(max(len(ratt), len(fick))) if ratt[i:i + 1] != fick[i:i + 1]]
        for i in olika[:5]: print(f"  {namn} rad {i + 1}: {fragor[i].decode('utf-8', 'replace')}")
        print(f"{namn}: {len(ratt)} frågor, {len(olika)} olika")
        fel += len(olika)
    shutil.copytree(ROT / "assets", ut / "assets", dirs_exist_ok=True)
    return fel + sum(kontroll_fragor(ut, namn) for namn in ("profil", "skript"))


def kontroll_fragor(ut, namn):
    par = [json.loads(rad) for rad in rader(DATA / f"{namn}.jsonl")]
    fil, svarsfil = ut / f"{namn}.txt", ut / f"{namn}-svar.txt"
    fil.write_text("".join(json.dumps(p["fraga"], ensure_ascii=False) + "\n" for p in par), encoding="utf-8", newline="\n")
    kor(BLOOD_PROFIL, fil, svarsfil, cwd=ut)
    svar = [json.loads(rad) for rad in rader(svarsfil)]
    olika = [i for i in range(max(len(par), len(svar))) if i >= len(par) or i >= len(svar) or par[i]["svar"] != svar[i]]
    for i in olika[:5]: print(f"  {namn} rad", i + 1, json.dumps(par[i], ensure_ascii=False)[:400] if i < len(par) else "")
    print(f"{namn}: {len(par)} frågor, {len(olika)} olika")
    return len(olika)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    if sys.argv[1:] == ["kontroll"]: sys.exit(1 if kontroll() else 0)
    if len(sys.argv) == 4 and sys.argv[1] == "spara": sys.exit(spara(*sys.argv[2:]))
    sys.exit(__doc__)
