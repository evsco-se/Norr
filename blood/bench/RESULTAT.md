# Prestandatest: Chrome, Brave, Norr och Norr-Blood

## Kort svar

**Norr-Blood är ungefär lika snabb som Norr i Rust när man använder den.** Starttid, sidladdning, Speedometer och RAM med tio flikar blev oavgjort. Båda använder samma webbmotor, och den gör det mesta av jobbet. Skillnaderna finns i de delar som är skrivna om.

**Bättre i Blood**

- Filtermotorn kontrollerar en adress på halva tiden, 2,0 µs mot 4,0 µs. Den gav samma svar som Rust på alla 120 000 adresser.
- Filterlistorna läses in 7 % snabbare, och filtermotorn behöver en tredjedel så mycket eget minne, 3,9 MB mot 12,0 MB.
- Programmet är mindre och går mycket snabbare att bygga. En del av det beror på att allt inte är portat.

**Sämre i Blood**

- Det färdiga filterindexet tar 40 % mer plats på disken, 10,6 MB mot 7,6 MB.
- Med en flik används 2 % mer RAM och 6 % mer reserverat minne.
- Starten räknas som oavgjord, men Rust hade lägst median och var snabbast i 7 av 10 varv vid första starten och i 6 av 10 vid upprepade starter. Skillnaden är ungefär 5–20 ms.

**Mot Chrome och Brave**

- Båda Norr startar snabbare. Första starten tar ungefär 0,6 sekunder, mot 0,8 i Brave och 0,9 i Chrome.
- Båda Norr använder ungefär 60 % mindre RAM med tio flikar, både direkt och efter fem minuters vila. Det reserverade minnet är däremot lika stort som i Chrome med tio flikar. Det blir mindre först när flikarna vilar.
- Annonssidan laddas snabbast i Norr. Norr stoppade 98,5 % av annonsanropen och Brave 97,0 %. Ingen av dem stoppade något riktigt innehåll.
- Speedometer blev 3 % bättre än i Brave och 10 % bättre än i Chrome.
- Chrome är snabbast på sidan med tung JavaScript, 240 ms mot ungefär 280 i Norr. Utan blockering är alla lika snabba där, så det är blockeringen som kostar.

## Tabeller

Varje ruta visar medianen. Inom parentes står första och tredje kvartilen, alltså gränserna för den mittersta hälften av mätningarna. Överlappar de två intervallen räknas skillnaden som oavgjord. Det gäller sista kolumnen, som jämför Norr-Blood med Norr i Rust.

<!-- tabeller börjar -->

### Starttid (lägre är bättre)

| | Chrome | Brave | Norr | Norr-Blood | Norr-Blood mot Norr |
|---|---|---|---|---|---|
| Första starten med ny profil, ms | 870 (841–903) | 789 (768–807) | 590 (571–601) | 608 (588–616) | oavgjort |
| Upprepad start, ms | 841 (804–857) | 605 (588–619) | 550 (520–571) | 555 (538–585) | oavgjort |

### Sidladdning med annonsblockering (lägre är bättre)

| | Chrome | Brave | Norr | Norr-Blood | Norr-Blood mot Norr |
|---|---|---|---|---|---|
| Enkel text, ms | 23,1 (21,8–27,1) | 45,9 (42,8–49,2) | 28,6 (25,2–36,0) | 32,7 (27,6–39,6) | oavgjort |
| Många bilder, ms | 174 (157–187) | 189 (173–199) | 185 (177–201) | 190 (185–196) | oavgjort |
| Tung JavaScript, ms | 240 (234–248) | 896 (881–914) | 283 (276–290) | 278 (271–284) | oavgjort |
| Många annonsanrop, ms | 276 (273–282) | 172 (170–174) | 153 (145–157) | 147 (145–153) | oavgjort |

### Sidladdning utan annonsblockering (lägre är bättre)

| | Chrome | Brave | Norr | Norr-Blood | Norr-Blood mot Norr |
|---|---|---|---|---|---|
| Enkel text, ms | 23,1 (21,8–27,1) | 41,4 (38,1–43,3) | 29,9 (25,3–36,7) | 32 (26,2–38,1) | oavgjort |
| Många bilder, ms | 174 (157–187) | 193 (174–200) | 191 (176–208) | 191 (174–205) | oavgjort |
| Tung JavaScript, ms | 240 (234–248) | 251 (246–261) | 245 (238–253) | 244 (237–247) | oavgjort |
| Många annonsanrop, ms | 276 (273–282) | 297 (295–300) | 306 (300–310) | 304 (299–308) | oavgjort |

### Minne och vila, alla processer tillsammans (lägre är bättre)

| | Chrome | Brave | Norr | Norr-Blood | Norr-Blood mot Norr |
|---|---|---|---|---|---|
| RAM, 1 flik, MB | 174 (172–177) | 127 (126–129) | 93,6 (93,5–93,9) | 95,8 (94,7–97,0) | **sämre** (+2 %) |
| RAM, 10 flikar, MB | 583 (576–587) | 564 (497–565) | 232 (229–268) | 233 (230–262) | oavgjort |
| RAM, 10 flikar efter 5 minuters vila, MB | 451 (448–463) | 413 (407–429) | 157 (156–187) | 159 (157–177) | oavgjort |
| Reserverat minne, 1 flik, MB | 280 (276–281) | 282 (281–282) | 153 (152–153) | 162 (161–163) | **sämre** (+6 %) |
| Reserverat minne, 10 flikar, MB | 786 (781–789) | 882 (837–909) | 782 (716–786) | 789 (743–794) | oavgjort |
| Reserverat minne efter vila, MB | 645 (642–658) | 734 (715–775) | 218 (217–527) | 228 (227–392) | oavgjort |
| Processer, 10 flikar, st | 22 | 18 | 21 | 21 | oavgjort |
| Processor i vila, 10 flikar, % av en kärna | 0,46 (0,33–0,63) | 0,25 (0,17–0,28) | 0,03 (0–0,11) | 0,03 (0,01–0,08) | oavgjort |

### Speedometer 3 (högre är bättre)

| | Chrome | Brave | Norr | Norr-Blood | Norr-Blood mot Norr |
|---|---|---|---|---|---|
| Resultat, poäng | 29,9 (29,8–30,0) | 31,9 (31,7–32,1) | 33,0 (32,6–33,2) | 32,9 (32,8–33,2) | oavgjort |

### Annonsblockering på testsidan

| | Chrome | Brave | Norr | Norr-Blood | Norr-Blood mot Norr |
|---|---|---|---|---|---|
| Stoppade annonsanrop, % | 0 | 97,0 | 98,5 | 98,5 | oavgjort |
| Dolda annonsytor, % | 0 | 55 | 55 | 55 | oavgjort |
| Riktiga anrop som stoppades, st | 0 | 0 | 0 | 0 | oavgjort |
| Riktigt innehåll som doldes, st | 0 | 0 | 0 | 0 | oavgjort |

### Filtermotorn för sig (lägre är bättre)

| | Norr | Norr-Blood | Norr-Blood mot Norr |
|---|---|---|---|
| Tid för en adress, µs per adress | 4,01 (3,98–4,03) | 2,00 (2,00–2,03) | **bättre** (-50 %) |
| Läsa in listorna från text, ms | 84,6 (84,3–87,0) | 78,7 (78,2–79,5) | **bättre** (-7 %) |
| Öppna ett färdigt index, ms | 1,93 (1,90–1,95) | 1,92 (1,89–2,03) | oavgjort |
| Indexets storlek på disk, MB | 7,59 | 10,6 | **sämre** (+40 %) |
| Eget minne, MB | 12,0 (11,9–12,1) | 3,92 (3,92–3,93) | **bättre** (-67 %) |
| Minne som används, med index, MB | 16,5 (16,5–16,5) | 13,7 (13,7–13,7) | **bättre** (-17 %) |

Svaren jämfördes för 120 000 adresser. Olika svar: 0.

### Bygge och storlek (lägre är bättre)

| | Norr | Norr-Blood | Norr-Blood mot Norr |
|---|---|---|---|
| Byggtid från tom mapp, s | 307 (300–316) | 39,4 (28,2–63,8) | **bättre** (-87 %) |
| Program och filterlistor på disk, MB | 22,5 | 18,3 | **bättre** (-19 %) |

Chrome har ingen inbyggd annonsblockering. Dess siffror är därför utan blockering i alla tabeller.

Antal mätningar bakom varje median: blockering 30, bygg 10, minne 10, motor 10, sidor 30, speedometer 10, start 10, vila 10.
<!-- tabeller slutar -->

Det färdiga indexet är större i Blood eftersom det är gjort för att läsas direkt från disken utan att tolkas om. Norr i Rust har dessutom delar som inte är portade (AI-assistent, lösenord, Chromecast och flera fönster). Byggtid och storlek går därför inte att jämföra rakt av. Byggtiden för Blood varierade mycket, från 21 till 76 sekunder.

## Så är det mätt

| | |
|---|---|
| Dator | Intel Core i9-13950HX, 32 GB RAM, Windows 11 Enterprise 10.0.26200, nätström, energischema Balanced |
| Chrome | 159.0.8154.113 |
| Brave | 159.1.101.68 |
| Norr och Norr-Blood | 0.8.1, release-byggen, med WebView2 159.0.4402.78 |

- **Profiler.** Varje mätning börjar med en ny testprofil utan egna tillägg. Brave och båda Norr får färdighämtade filterlistor, så att ingen hämtar något under mätningen. Båda Norr har samma sex listor.
- **Fönster.** Alla får samma storlek och ligger överst.
- **Ordning.** Webbläsarna körs i blandad ordning i varje varv. Ett extra varv körs först som uppvärmning och räknas inte.
- **Starttid.** Från att processen startas till att en lokal sida är färdigladdad.
- **Sidor.** Fyra sidor från en server på datorn. Annonssidan gör 66 anrop till annons- och spårningsadresser och 32 riktiga. Alla namn pekas om till den egna datorn, så inget anrop når internet. Servern väntar 25 ms innan den svarar för en främmande adress.
- **RAM.** Privat arbetsmängd för alla webbläsarens processer, samma tal som ”Minne” i Aktivitetshanteraren. Reserverat minne är det som processerna har bett Windows om, även sådant som ligger i växlingsfilen.
- **Filtermotorn.** Två små program som bara innehåller motorn. De får samma listor och samma 120 000 adresser.

Rådata finns i [`radata/fas4`](radata/fas4). Mätningen från fas 2, innan något var portat, finns i [`radata/fas2`](radata/fas2) och är inte inblandad här. Under den var skärmen låst. En avbruten mätning från före den snabbare starten finns i [`radata/fore-snabb-start`](radata/fore-snabb-start).

## Vad som är osäkert

- **Datorn kan ha använts lite under mätningen.** Skärmen låser sig själv efter tio minuter utan rörelse, men den var upplåst under alla mätningar av webbläsarna. Den låstes först när byggtiderna mättes. Webbläsarna kördes i blandad ordning, så en störning bör inte gynna någon särskild.
- **Chrome har ett tillägg som en policy på datorn installerar** av sig självt även i nya profiler. Det kan göra Chrome långsammare och ge högre minnesanvändning.
- **Första starten är med ny profil, inte efter omstart av datorn.** Programfilerna låg redan i minnet.
- **Andra program var igång.** Belastningen från dem var låg.
- **Sidorna är konstgjorda.** Verkliga sidor har andra annonser, fler skript och ett riktigt nät emellan.
- **Det här är en enda dator.** Andra datorer kan ge andra skillnader.

## Kör om

```powershell
powershell -ExecutionPolicy Bypass -File blood\bench\Kor.ps1
```

Skriptet kör alla test, sparar rådata och gör tabellerna. Bygg båda Norr-versionerna först, och ha Chrome och Brave stängda. Första gången hämtas filterlistor och Speedometer. Är skärmen låst behövs även `-TillatLast`.
