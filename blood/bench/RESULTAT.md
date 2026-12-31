# Prestandatest: Chrome, Brave, Norr och Norr-Blood

## Andra etappen med alla fem funktionerna

**Filterindexet klarade båda målen.** På disk minskade det från 10,58 MB till 7,54 MB. I [en direkt jämförelse med gamla Blood](#ett-mindre-och-snabbare-filterindex) sjönk tiden per adress från 2,08 till 1,83 µs. Alla 120 000 svar stämde med Rust. Av adresserna blockerades 47 263.

**Starten blev oavgjord.** Norr-Blood hade en något lägre median första gången och en något högre vid upprepad start. Båda kvartilintervallen överlappar Rusts. [Startprovet](#start) visar att Norr väntade på WebView2 även när profilen var läst och verktygsfältet klart.

**Text tog ungefär lika lång tid som i Rust. Tung JavaScript missade målet med 21 ms.** Blockeringen kostade 34 ms i båda programmen. I [ett separat prov](#tung-javascript) gick en stor del av extratiden åt till att räkna om layouten med två annonsregler som läser stilen på elementen. Vi behöll skyddet. På annonssidan blev båda programmen ungefär dubbelt så snabba med blockering som utan.

**Med en flik använder Blood fortfarande mer minne än Rust.** Skillnaden blev 1,30 MB i RAM och 8,85 MB i reserverat minne. Med tio flikar blev resultatet oavgjort. Nya och gamla Blood var också oavgjorda på samtliga minnesmått.

### Norr och Norr-Blood i samma prov

Vi körde releasebygget `df5a938` med nya profiler och sex lokala filterlistor den 31 december 2026. Start och sidor mättes med `Kor.ps1` i två separata omgångar om 20 varv vardera. Filtermotorn mättes i samma omgång som sidorna. Skärmen var låst och vi använde `-TillatLast`. Varv 0 är uppvärmning. Tabellen visar median och första till tredje kvartilen. När intervallen överlappar är resultatet oavgjort.

| Mått | Norr i Rust | Norr-Blood | Bedömning |
|---|---:|---:|---|
| Första starten, ms | 566 (544–573) | 560 (549–574) | Oavgjort |
| Upprepad start, ms | 514 (494–532) | 516 (498–530) | Oavgjort |
| Enkel text, ms | 31,0 (26,1–37,0) | 30,6 (27,1–36,8) | Oavgjort |
| Många bilder, ms | 184 (168–191) | 187 (167–194) | Oavgjort |
| Tung JavaScript, ms | 277 (270–284) | 276 (269–285) | Över målet 255 ms |
| Tung JavaScript utan blockering, ms | 243 (237–249) | 242 (235–249) | Oavgjort |
| Annonssida, ms | 146 (143–152) | 150 (143–152) | Oavgjort |
| Annonssida utan blockering, ms | 303 (299–308) | 302 (298–306) | Oavgjort |
| Tid per adress, µs | 4,04 (4,02–4,06) | 1,82 (1,80–1,83) | Snabbare i Blood |
| Index på disk, MB | 7,59 | 7,54 | Under målet 7,6 MB |
| Läsa listorna från text, ms | 86,4 (85,7–87,8) | 77,0 (76,2–77,8) | Snabbare i Blood |
| Öppna färdigt index, ms | 1,99 (1,91–2,08) | 1,37 (1,35–1,41) | Snabbare i Blood |
| Filtermotorns eget minne, MB | 11,9 (11,9–12,0) | 4,02 (3,93–4,02) | Mindre i Blood |
| Filtermotorns RAM med index, MB | 16,4 (16,4–16,5) | 11,0 (11,0–11,0) | Mindre i Blood |

Blockeringen var på om inget annat anges. Båda stoppade 98,5 % av annonsanropen och dolde 55 % av annonsytorna. Inga riktiga anrop stoppades och inget riktigt innehåll doldes på testsidan. [Startvärden](radata/delar2/start.csv) och [värden för sidor, blockering och filtermotor](radata/delar2/sidor-motor.csv) innehåller också uppvärmningen.

### Minne med en och tio flikar

Vi jämförde Rust, gamla Blood (`47ad9da`) och nya Blood i samma omgång. Varje version fick nya profiler med sina egna index byggda från samma sex listor. Blockeringen var på. Vi körde 20 varv i blandad ordning med låst skärm och `-TillatLast`.

| Mått, MB | Norr i Rust | Gamla Blood | Nya Blood |
|---|---:|---:|---:|
| RAM med en flik | 93,71 (93,41–94,05) | 95,03 (94,77–95,38) | 95,01 (94,83–95,16) |
| Reserverat med en flik | 152,63 (152,31–153,21) | 161,78 (161,31–162,26) | 161,48 (161,12–161,93) |
| RAM med tio flikar | 231,19 (228,34–267,48) | 231,18 (230,02–266,73) | 232,23 (229,73–270,36) |
| Reserverat med tio flikar | 786,00 (722,90–787,66) | 787,77 (728,29–793,26) | 783,36 (726,73–791,67) |

I provet med en flik reserverade huvudprogrammet 9,04 MB i Rust, 17,22 MB i gamla Blood och 17,04 MB i nya Blood. Huvudprogrammet står därmed för större delen av skillnaden mot Rust. Se även [mätningen under starten](#minne-med-en-textflik).

Med tio flikar fick vi två tydliga grupper i alla tre versionerna. Vi delade observationerna vid 250 MB efter mätningen. 39 observationer låg mellan 227 och 249 MB och 21 låg mellan 266 och 309 MB. Den högre gruppen förekom 6 gånger i Rust, 6 i gamla Blood och 9 i nya Blood. Alla 60 prov hade 21 processer var, varav 15 sidprocesser.

| Processer med tio flikar, median i MB | RAM i lägre gruppen | RAM i högre gruppen | Reserverat i lägre gruppen | Reserverat i högre gruppen |
|---|---:|---:|---:|---:|
| Huvudprogrammet | 9,57 | 9,47 | 19,76 | 19,63 |
| WebView2:s huvudprocess | 48,84 | 48,80 | 58,53 | 58,44 |
| Grafikprocessen | 81,09 | 81,68 | 111,79 | 112,27 |
| Alla 15 sidprocesserna tillsammans | 73,94 | 113,27 | 575,95 | 508,40 |

I den högre gruppen använde sidprocesserna 39,33 MB mer RAM men reserverade 67,55 MB mindre. Det visar var skillnaden uppstår. Vi vet ännu inte vad som får WebView2 att växla mellan nivåerna.

Det här var ett delprov. En tillfällig kopia av `Matare.cs` körde samma minnesprov fram till och med avläsningen för tio flikar. Fem avläsningar gav en median för varje program och läge. Vi sparade också minnet per process vid samma avläsningar och grupperade efter processens uppgift först efter mätningen av alla tre programmen i varje varv. Summorna stämde med samtliga 360 mätvärden, inklusive antal processer. Vi utelämnade den efterföljande femminutersvilan. Delprovet säger därför inget om minnet efter vila.

[Rådata för minne](radata/delar2/minne.csv) och [fem avläsningar per processgrupp](radata/delar2/roller.csv). `Norr-Fore` är den gamla Blood-versionen och `renderer` är en sidprocess.

## Tidigare mätning med fyra webbläsare

Följande slutsatser och tabeller gäller den tidigare versionen i `fas4`, innan de fem funktionerna tillkom. Den nya mätningen med alla fyra webbläsarna väntar på att Chrome och Brave kan stängas. Jämför bara program som kördes i samma omgång.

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

## Tabeller från fas 4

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

I fas 4 var det färdiga indexet större i Blood. Då saknades ännu AI-assistent, lösenord, Chromecast, flera fönster och snabblista. Byggtid och storlek går därför inte att jämföra rakt av. Byggtiden för Blood varierade mycket, från 21 till 76 sekunder.

## Så mätte vi i fas 4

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

## Vad som är osäkert i fas 4

- **Datorn kan ha använts lite under mätningen.** Skärmen låser sig själv efter tio minuter utan rörelse, men den var upplåst under alla mätningar av webbläsarna. Den låstes först när byggtiderna mättes. Webbläsarna kördes i blandad ordning, så en störning bör inte gynna någon särskild.
- **Chrome har ett tillägg som en policy på datorn installerar** av sig självt även i nya profiler. Det kan göra Chrome långsammare och ge högre minnesanvändning.
- **Första starten är med ny profil, inte efter omstart av datorn.** Programfilerna låg redan i minnet.
- **Andra program var igång.** Belastningen från dem var låg.
- **Sidorna är konstgjorda.** Verkliga sidor har andra annonser, fler skript och ett riktigt nät emellan.
- **Det här är en enda dator.** Andra datorer kan ge andra skillnader.

## Ett mindre och snabbare filterindex

Den 31 december jämförde vi ändringarna en i taget. Varje omgång hade ett uppvärmningsvarv och 20 räknade varv i växlande ordning. Vi körde releasebyggen med alla sex listorna och samma 120 000 adresser som i huvudmätningen. Tiden gäller den tredje genomgången av adresserna, som i `Matare.cs`. Alla varianter stoppade 47 263 anrop.

| Omgång och ändring | Index, MB | µs per adress, median (kvartiler) |
|---|---:|---:|
| 1. Före (`fore`) | 10,58 | 2,079 (2,064–2,121) |
| 1. Jämnare storlek på tabellerna (`tabell`) | 9,18 | 2,148 (2,110–2,213) |
| 1. Dessutom kortare poster för enkla värdnamn (`kort`) | 7,54 | 2,219 (2,178–2,253) |
| 1. Dessutom pröva nyckelord före reguljära uttryck (`ord`) | 7,54 | 2,084 (2,057–2,156) |
| 2. Före (`fore`) | 10,58 | 2,076 (2,055–2,227) |
| 2. Alla ändringar från omgång 1 (`ord`) | 7,54 | 2,041 (2,009–2,133) |
| 2. Dessutom slå upp måldomäner först vid behov (`vard`) | 7,54 | 1,827 (1,809–1,855) |

Det mindre indexet kostade först tid. Genom att pröva billigare regler först och spara in onödiga uppslag kom vi under ursprungstiden. I andra omgången sjönk medianen för kontroll av det färdiga indexet från 2,16 till 1,70 ms. Att bygga indexet från text tog 82,8 respektive 87,1 ms, oavgjort inom spridningen.

Rådata för [första omgången](radata/filter2/matt.csv) och [andra omgången](radata/filter2/vard.csv) innehåller också uppvärmningen som varv 0. MB är här liksom i huvudmätningen 1 048 576 byte.

## Var tar tiden och minnet vägen?

Den 31 december undersökte vi version `47ad9da` med nya testprofiler, sex filterlistor och låst skärm. Vi använde releasebyggen och tillfälliga mätpunkter. Siffrorna här är till för att hitta orsaker och ingår inte i huvudtabellerna.

### Start

Median i ms från att processen startades, efter ett uppvärmningsvarv. Den här korta körningen med `-TillatLast` hade tre första och nio upprepade starter.

| Händelse | Första | Upprepad |
|---|---:|---:|
| Blood börjar köra huvudprogrammet | 34 | 41 |
| WebView2 får beställningen av första fliken | 59 | 64 |
| Profilen är läst och verktygsfältet ritat | 175 | 151 |
| WebView2 lämnar över fliken | 452 | 438 |
| Norr ber fliken öppna adressen | 453 | 439 |
| Testsidan är laddad | 565 | 542 |

WebView2 arbetade redan medan Norr läste profilen och ritade. När fliken var klar tog det drygt en millisekund att begära sidan. Hanteringen av alla `WebResourceRequested` i programmet tog tillsammans ungefär 0,9 ms per start. Det måttet omfattar inte tiden inne i WebView2.

### Tung JavaScript

På testsidan skapas 16 000 element. Sidan ändrar sedan stilen på 4 000 rader och tvingar fram en ny layout fem gånger. Med en ny process per prov, 20 gånger per läge i växlande ordning, tog de sista fyra omräkningarna 96,3 ms (82,6–103,8) med skydd och 55,3 ms (50,3–63,7) med undantag för webbplatsen. Båda lägena använder samma nätverksfilter i WebView2 och samma startskript.

För att skilja CSS från nätverk och skript upprepade vi bara layoutarbetet i tomma dokument i samma WebView2. Tabellen visar alla fem passen tillsammans, 20 prov per rad efter uppvärmning. Vi varierade stilmallen i testdokumentet. Webbläsarens skydd förblev på.

| Regler i testdokumentet | Tid, ms |
|---|---:|
| Inga annonsregler | 101 (94–109) |
| Alla 732 regler | 138 (132–154) |
| Enbart de två reglerna som läser attributet `style` | 128 (121–137) |
| Övriga 730 regler | 98 (94–104) |

I ett nytt prov med alla regler tog originalet 169 ms (157–181), en omskrivning med `:is()` 167 ms (149–177) och omvänd ordning på villkoren 164 ms (158–186). Det blev oavgjort. Vi behöll originalet. En fördröjd kontroll skulle låta sidans skript läsa av en synlig annons innan den doldes.

### Minne med en textflik

Vi mätte de två versionerna två gånger vardera med `-TillatLast` och skilde på huvudprogrammet och webbmotorns processer. Här visas båda observationerna i MB.

| Del | Rust | Blood |
|---|---:|---:|
| Huvudprogram, RAM | 6,31 / 6,42 | 7,09 / 7,09 |
| Huvudprogram, reserverat | 9,00 / 9,09 | 17,23 / 17,22 |
| WebView2, RAM | 87,15 / 87,87 | 90,37 / 87,93 |
| WebView2, reserverat | 143,32 / 144,12 | 147,41 / 144,08 |

I ett separat prov ökade det reserverade minnet i huvudprogrammet med 4 MB när databasen förbereddes och drygt 4 MB när Direct2D avslutade första ritningen. Vi har inte kunnat avgöra vilken del som begär de 4 MB under databasstarten. Mätningen visar heller inte hur mycket av samma arbete som ingår i Rusts siffror.

## Start och minne efter filter, fönster och snabblista

Vi körde de fyra versionerna i blandad ordning på samma dator den 31 december. Varje version fick nya provprofiler med samma sex listor, skyddet på och ett index byggt av den egna versionen. Skärmen var låst och vi använde `-TillatLast`. Mätaren rapporterade ibland mer än 8 % processorlast från annat. Alla varv finns kvar.

Varje rad visar median och de två kvartilerna. Efter uppvärmning gav 20 varv 20 första starter, 60 upprepade starter och 20 minnesprov per version. Vi använde startprovet och den första delen av minnesprovet med en flik. Där slutade provet innan de övriga nio flikarna öppnades.

Intervallen överlappar för varje steg. Vi kan alltså varken visa en tydligt snabbare start eller en säker försämring här. Reserverat minne ökade med 0,92 MB i median från första till sista versionen.

| Releasebygge | Första start, ms | Upprepad start, ms | RAM, MB | Reserverat, MB |
|---|---:|---:|---:|---:|
| Före ändringarna | 560,5 (550,7–594,7) | 531,0 (506,9–558,6) | 94,88 (94,48–95,16) | 161,21 (160,73–161,83) |
| Nytt filterindex | 558,8 (538,0–591,6) | 532,5 (511,5–547,4) | 94,80 (94,58–95,13) | 161,31 (160,83–161,96) |
| Även flera fönster | 562,6 (544,0–581,1) | 528,4 (514,1–550,9) | 95,08 (94,87–96,05) | 161,56 (161,14–162,66) |
| Även snabblistan | 566,5 (545,0–585,7) | 524,9 (507,8–541,9) | 95,08 (94,66–96,91) | 162,13 (161,08–163,69) |

[Rådata med alla varv](radata/delar1/matningar.csv)

## Start och minne efter lösenord, AI och Cast

Vi upprepade provet ovan i samma ordning för testerna, med blandad ordning för programmen. Snabblistan är med i båda omgångarna. Varje omgång bedöms för sig. Vi körde med låst skärm och `-TillatLast`. Mätaren registrerade vid några tillfällen högre belastning än 8 % från andra program.

Med alla delarna steg medianen för första start med 7,3 ms och för upprepad start med 3,7 ms jämfört med versionen med snabblistan. En flik använde 0,27 MB mindre RAM och reserverade 0,32 MB mindre. Samtliga intervall överlappar. Inget av de tre stegen gav en säker skillnad när funktionerna var oanvända.

| Releasebygge | Första start, ms | Upprepad start, ms | RAM, MB | Reserverat, MB |
|---|---:|---:|---:|---:|
| Med snabblistan | 547,9 (539,6–563,5) | 512,8 (492,9–528,6) | 95,35 (94,99–96,08) | 161,93 (161,59–163,19) |
| Även lösenord och Hello | 552,7 (543,3–566,6) | 516,7 (495,6–535,2) | 95,10 (94,86–97,51) | 162,04 (161,40–164,18) |
| Även AI och lokala modeller | 548,2 (541,2–573,6) | 511,7 (495,3–534,5) | 95,21 (94,93–95,53) | 161,67 (161,17–162,94) |
| Även Cast | 555,2 (546,6–567,6) | 516,4 (498,2–536,8) | 95,08 (94,95–95,28) | 161,61 (161,24–162,21) |

[Rådata med alla varv](radata/delar2/matningar.csv)

## Kör om

```powershell
. .\blood\miljo.ps1
& .\blood\bench\Kor.ps1 -Varv 10
```

Skriptet kör alla test, sparar rådata och gör tabellerna. Bygg båda Norr-versionerna först, och ha Chrome och Brave stängda. Första gången hämtas filterlistor och Speedometer. Är skärmen låst behövs även `-TillatLast`.
