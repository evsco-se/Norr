# Prestandatest: Chrome, Brave, Norr och Norr-Blood

@@SVAR@@

## Tabeller

Varje ruta visar medianen. Inom parentes står första och tredje kvartilen, alltså gränserna för den mittersta hälften av mätningarna. Överlappar de två intervallen räknas skillnaden som oavgjord. Det gäller sista kolumnen, som jämför Norr-Blood med Norr i Rust.

<!-- tabeller börjar -->
<!-- tabeller slutar -->

Det färdiga indexet är större i Blood eftersom det är gjort för att läsas direkt från disken utan att tolkas om. Norr i Rust har dessutom delar som inte är portade (AI-assistent, lösenord, Chromecast och flera fönster). Byggtid och storlek går därför inte att jämföra rakt av.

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

Rådata finns i [`radata/fas4`](radata/fas4). Mätningen från fas 2, innan något var portat, finns i [`radata/fas2`](radata/fas2) och är inte inblandad här.

## Vad som är osäkert

- **Skärmen var låst.** Datorn låser sig själv efter tio minuter. Alla fyra mättes under samma förhållanden, men tider som beror på hur bilden ritas kan bli annorlunda med upplåst skärm.
- **Chrome har ett tillägg från arbetsgivaren** som installeras av sig självt även i nya profiler. Det kan göra Chrome långsammare och ge högre minnesanvändning.
- **Första starten är med ny profil, inte efter omstart av datorn.** Programfilerna låg redan i minnet.
- **Andra program var igång**, bland annat Teams och Word. Belastningen från dem var låg.
- **Sidorna är konstgjorda.** Verkliga sidor har andra annonser, fler skript och ett riktigt nät emellan.
- **Det här är en enda dator.** Andra datorer kan ge andra skillnader.

## Kör om

```powershell
powershell -ExecutionPolicy Bypass -File blood\bench\Kor.ps1
```

Skriptet kör alla test, sparar rådata och gör tabellerna. Bygg båda Norr-versionerna först, och ha Chrome och Brave stängda. Första gången hämtas filterlistor och Speedometer. Är skärmen låst behövs även `-TillatLast`.
