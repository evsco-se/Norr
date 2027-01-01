# Norr i Blood – analys och plan

**Status efter tredje etappen av portningen**

Alla fem delarna har kod i webbläsaren. Prov med låtsasservrar och en lokal mottagare beskrivs nedan. Återdockning med synlig flikrad, Windows Hello och riktig Chromecast återstår att kontrollera. [`bench/RESULTAT.md`](bench/RESULTAT.md) skiljer den tidigare jämförelsen av fyra webbläsare från de nya delmätningarna. Rust-versionens 145 ordinarie tester går igenom. Ytterligare 11 körs bara på begäran och är inte körda.

Analysen från fas 1 står längre ned och är oförändrad. Först kommer läget i dag.

## Läget

| Del | Läge | Kontrollerat |
|---|---|---|
| Filtermotor (`norr/filter`) | Portad | Med alla sex listorna gav både det gamla och det nya indexet samma svar som Rust på 120 000 adresser och 17 697 sidor. Även 144 slumpade listor med 216 000 adresser gav samma svar. [Mätning av indexformat 2](bench/RESULTAT.md#ett-mindre-och-snabbare-filterindex). |
| Inställningar, bokmärken, historik, session och adresstolkning (`norr/user`) | Portad | Mot Rust: slumpade frågor, 0 oväntade skillnader |
| Skriptsystem (`norr/script`, `app/jobs`, `app/panel`): stegskript, egen JavaScript, mål, loopar, rutor och filläsare | Portat | Mot Rust: slumpade frågor, 0 skillnader. I programmet: genomgången. |
| Fönster, flikar, adressfält, menyer, drag och släpp (`app`) | Portat | Ctrl+N, privat fönster, flytt till nytt fönster, Esc, stängning och återställning efter avbrott är provade. Återdockning behöver en synlig flikrad. |
| Lösenord och Alltid inkognito | Infört | Fem programprov med och utan minneskontroll och 5 000 slumpfall för Hello-gränssnittet. Riktig verifiering återstår. |
| AI-assistent och lokala modeller | Infört | Lokala provservrar för Ollama och LM Studio. Inga hämtade modeller, externa AI-tjänster eller riktiga nycklar. |
| Chromecast | Infört | Lokal TLS-mottagare och simulerad YouTube-tjänst. Riktig Chromecast återstår. |
| Snabblista i aktivitetsfältet | Portad | De fem kommandona vid start och vid överlämning, fönstrets omstartskommando och en tillfällig lista via Windows COM. Den vanliga Start-menyn har lämnats orörd. |
| Webbmotorn (`app/win/web.cpp`): sidor, hämtade filer, behörigheter, ljud, helskärm, vila | Portat | Genomgången |
| Menysidor: inställningar, bokmärken, historik, hämtade filer, annonsblockering, startsida, om | Portade. Sidornas egen HTML och JavaScript är oförändrad. | Genomgången |
| Hämtning av nya filterlistor (`app/update.blood`) | Portad | En hämtning på riktigt av EasyList och EasyPrivacy |

### Så hänger det ihop

| Mapp | Innehåll |
|---|---|
| `norr/` | Alla regler, i ren Blood utan anrop till Windows |
| `app/` | Webbläsaren. Alla beslut fattas i Blood. |
| `app/win/` | Ett tunt skikt i C++ mot Windows, Direct2D och WebView2. Det gör om meddelanden till händelser och fattar inga beslut. |
| `tools/` | Program som svarar på samma frågor som Rust-versionen, för jämförelsen |
| `facit/` | Frågor och svar från Rust-versionen |
| `bench/` | Prestandatesterna och deras resultat |

Windows vill ha svar direkt, även mitt i en egen slinga, till exempel när fönstret dras i storlek. Därför har meddelandeslingan en egen fiber. Bloods huvudprogram är en vanlig slinga som tar emot en händelse i taget och svarar på den.

Webbmotorn behöver ungefär 0,4 sekunder för att starta. Därför ber programmet om den och en första sida direkt, innan profilen är läst. Ska den första fliken vara i inkognito stängs den sidan oanvänd. Rust-versionen gör på liknande sätt.

### Flera fönster

Alla fönster för samma profil delar process, databas, filter och webbmiljö. Varje fönster har sina egna flikar och sitt eget adressfält. `Ctrl+N` öppnar ett fönster och `--incognito` öppnar ett privat fönster. `Ctrl+Skift+N` öppnar fortfarande en privat flik. En adress som lämnas över vid en andra start kontrolleras på nytt av mottagaren.

När du drar ut en flik flyttar Norr dess WebView2-kontroll. `Esc` ångrar flytten. Sessionen omfattar de vanliga flikarna i alla fönster i den ordning fönstren öppnades. En flytt som pågår lämnar den senast sparade sessionen orörd.

I programprov 6 kontrolleras bland annat inmatad text, rulläge, historik och sidans starttid. Del 7 prövar släpp på flikraden i ett annat fönster. Låsskärmen skymmer flikraden för Windows funktion `WindowFromPoint`. Kör då de övriga delarna med `-Del 1,2,3,4,6,8,10` och kör `-Del 7` när datorn är upplåst. Del 7 kunde inte slutföras med låst skärm.

### Snabblista

Norr-Blood använder program-id `Norr.Blood.Browser` och genvägen `Norr-Blood.lnk` för att inte ta över Rust-versionens ikon. Finns redan en annan genväg med det namnet används i andra hand `Norr-Blood webbläsare.lnk`. Windows får bara sökvägen till programmet, dess ikon och de fem fasta valen för nytt fönster, inkognito, bokmärken, historik och inställningar.

Vid vanlig start publiceras listan på en arbetstråd. En befintlig genväg till en annan kopia ändras bara vid uttrycklig registrering med `--register-start-menu`. En anpassad genväg lämnas orörd. Med `NORR_PROFILE` satt publiceras ingen lista och inga genvägar skapas, inte heller vid uttrycklig registrering.

### Lösenord och Alltid inkognito

`Ctrl+Skift+P` öppnar lösenordssidan eller panelen för aktuell HTTPS-sida. Windows DPAPI krypterar varje lösenord för sig och skyddar sedan hela listan. Vid hämtning av listan lämnas lösenorden krypterade. Valvet har samma JSON-struktur som Rust och använder Norr-Bloods eget DPAPI-skydd.

För att visa ett lösenord eller ändra listan ”Alltid inkognito” krävs Windows Hello. Svaret måste gälla den senaste frågan, samma fönster, flik och dokument. WebView2 måste fortfarande visa samma adress och den valda inloggningen får inte ha ändrats i ett annat fönster. Ett svar gäller en enda gång, i högst 90 sekunder. Ett visat lösenord döljs efter 15 sekunder. Domänlistan låses efter en minut. Även en låst lista används för att öppna sidor i inkognito.

Manuell ifyllning kräver att användaren bekräftar adressen. Precis som i Rust visar programmet då ingen Hello-fråga. Hjälpskriptet körs i en isolerad miljö. Uppgifterna ges som separata argument, och formuläret skickas aldrig automatiskt.

Del 8 använder en låtsassida med lokal HTTPS-adress. WebView2 får svaret direkt från provprogrammet. Del 9 körs separat när en testare kan svara på två riktiga Windows Hello-frågor. Inget av proven för lösenord tar skärmbilder. I första körningen stannade ett prov vid ett menybyte. Det använder nu panelens egen Esc-hantering i båda stegen. Provet för klartext går igenom filerna på nytt om WebView2 fortfarande städar efter sig. En träff på klartext avbryter direkt. Efter ändringarna gick alla fem prov igenom med och utan minneskontroll.

### Så bygger och startar du

```powershell
powershell -ExecutionPolicy Bypass -File blood\bygg.ps1
blood\target\norr-blood\norr-blood.exe
```

Profilen ligger i `%LOCALAPPDATA%\Norr-Blood`. Norrs vanliga profil rörs inte. Med miljövariabeln `NORR_PROFILE` väljer du en annan mapp.

### AI-assistent och lokala modeller

AI är avstängd från början. `Ctrl+Skift+A` öppnar assistenten när funktionen är på. Inspelning av handlingar, granskning av steg och bifogad sidtext stannar i panelen tills användaren skickar en fråga. Webbskript använder den befintliga bekräftelsen för `ai.ask`.

Blood kontrollerar leverantör, protokoll, server, sökväg, svarsstorlek och svarsformat. Lokala tjänster får endast använda uttryckliga adresser till den egna datorn. WinHTTP följer inte omdirigeringar och skickar inga kakor. Nycklar krypteras med DPAPI. Ett privat fönster får inte skriva historik eller spara en ny nyckel.

Del 10 startar egna servrar på `127.0.0.1`. Installation och förlopp simuleras av servern. På provdatorn gick det att lyssna på `::1`, men inte att ansluta där. Det separata TCP-provet gav Windows-fel 10060. IPv6-transporten är därför oprövad.

### Casta

När man öppnar Casta söker Windows efter enheter i det lokala nätverket under fyra sekunder. Blood kontrollerar både adressen och valet i listan. Direktuppspelning använder en videolänk utan kakor eller inloggningsuppgifter. För YouTube skickas videons id och starttid. Den lokala spelaren pausas när mottagaren bekräftar uppspelning. Skärmdelning med Windows är ett eget val.

Cast använder Schannel med stöd för mottagarens självsignerade certifikat, som i Rust. Det identifierar inte tv:n. Välj bara en känd enhet på ett nätverk som du litar på. Vanliga HTTPS-anrop inklusive YouTube använder WinHTTP med ordinarie certifikatkontroll.

Prov 11 bygger en separat kopia med en egen enhetslista. I det bygget kan Cast och YouTube bara gå till låtsasmottagaren på `127.0.0.1` port 8009 och 8010. Den riktiga körbara filen har inget sådant läge.

### Fart och minne i tredje etappen

- När pekaren rör sig över fönstret räknar Blood ut vilka markeringar som kan ha ändrats. Windows ritar om dem. Vid andra väntande ändringar ritas hela fältet som tidigare. I C++-provet jämför vi även pixlar inom och utanför två omritade områden vid fem skalor.
- Adressförslagen använder referenser till historiken, slår ihop dubbletter med `std.SecureMap` och väljer de sju bästa när alla poäng är kända. Domänlistan kontrolleras även under inmatning. Ctrl+L markerar adressen också efter Esc. Programprov 8 skriver samma början av adressen före, under och efter ett fel i listan Alltid inkognito.
- Filtermotorn undviker onödiga uppslag i suffixlistan. När alla valda regler för en sida stämmer överens med föregående urval kan en vanlig flik återanvända den färdiga stilmallen. Inkognitoflikar går förbi det gemensamma minnet, som töms vid byte av filterindex.
- [Jämförelser med föregående releasebygge](bench/RESULTAT.md#snabbare-arbete-i-blood-den-1-januari-2027) visar tiden för varje del, start, sidladdning och minne. Vi mätte med låst skärm och `-TillatLast`. Att se musmarkeringen på en fysisk skärm återstår.

Samtliga 122 Blood-tester klarade ordinarie prov, `--guard` och release. De 46 automatiska programproven och de två tv-proven gick igenom i release och med AddressSanitizer. Vi prövade även det särskilda bygget för minnesbrist. Det skärpta adressprovet med End och Ctrl+L kördes separat i båda lägena. C++-skalet klarade 8 828 slumprundor fördelade på fyra frön, inklusive 400 pixeljämförelser. Proven för snabblista, Hello, HTTP och Cast gick igenom. Rust fick 145 godkända och 11 överhoppade tester. Alla nio skripttester och de äldre WebView2-proven gick igenom.

Rust och Blood gav identiska svar på 120 000 adresser och 17 697 sidkontroller. Av adresserna blockerades 47 263. Vi fick också samma resultat på 204 000 adresser med 136 slumpade listor, 20 000 profilfrågor och 20 000 skriptfrågor. Inget riktigt Hello-godkännande eller någon fysisk tv ingick.

### Senaste provningen av andra etappen

- Alla 115 Blood-tester klarade ordinarie körning, `--guard` och release med Blood 0.0.28. Samma arbetsyta testas från både `app` och `norr`.
- 46 programprov gick igenom i release och under AddressSanitizer. Provet för minnesbrist gick igenom i sitt särskilda bygge. Båda tv-proven gick igenom i separata provbyggen med och utan AddressSanitizer.
- Fönsterskalet klarade fyra slumpfrön. Med minneskontroll klarade snabblistan 500 slumpfall, Hello-gränssnittet 5 000, WinHTTP 3 000 och Cast 5 000. Testet av simulerade DNS-svar täcker även en full kö, avbrutna sökningar och återkallade adresser.
- Alla nio JavaScript-tester och de äldre WebView2-proven gick igenom. Det finns ingen automatisk bekräftelse av Windows Hello. Prov 7, 9 och en fysisk Chromecast behöver en person vid datorn.

### Så körs kontrollerna

Kör från projektroten i PowerShell. Börja i varje nytt fönster med `. .\blood\miljo.ps1`. Kontrollera att `blood --version` visar 0.0.28. Med `$env:BLOOD_OFFLINE='1'` och `$env:CARGO_NET_OFFLINE='true'` använder byggverktygen bara lokala beroenden.

| Vad | Kommando |
|---|---|
| Bloods egna tester | `blood test`, `blood test --guard` och `blood test --release` i `blood\norr`, efter `. ..\miljo.ps1`. Kör även `blood test --all-errors` i `blood\app`. |
| Hela webbläsaren, 47 prov | `blood\app\prov\Genomgang.ps1` efter `blood\bygg.ps1` |
| Vilande flikar vid minnesbrist | Samma, med `-Del 5` och ett bygge med `-DNORR_PROV_MEMORY` i `app/package.blood` |
| Samma prov med minneskontroll | `blood\bygg.ps1 -Minneskontroll -Ut MAPP` och `Genomgang.ps1 -Program MAPP\norr-blood.exe` |
| Slumpade indata till C++-skiktet, med minneskontroll | `blood\app\prov\Skal.ps1` |
| Snabblista med minneskontroll, tillfälligt id och egna genvägar | `blood\app\prov\Tasks.ps1` |
| DNS-SD och Schannel med minneskontroll i PowerShell 7 | `blood\app\prov\Cast.ps1` |
| Del 11, lokal tv och YouTube-tjänst i ett separat bygge | `blood\app\prov\ProvCast.ps1` och `blood\app\prov\ProvCast.ps1 -Minneskontroll` |
| WinHTTP med lokal provserver och minneskontroll | `blood\app\prov\Http.ps1` |
| Avbrutna och felaktiga Hello-svar med minneskontroll | `blood\app\prov\Hello.ps1` |
| Riktig verifiering med Windows Hello i en tillfällig profil | `blood\app\prov\Genomgang.ps1 -Del 9 -WindowsHello` |
| Mot sparat facit från Rust | `python blood\facit\spara.py kontroll` |
| Slumpade filterlistor mot Rust | `python blood\facit\slump\slump.py --fro 1` |
| Slumpade profilfrågor mot Rust | `python blood\facit\slump\profil.py RUST BLOOD MAPP --fro 1`, med `--skript` för skriptsystemet |

`blood\facit\data` innehåller 3 000 adresser, 400 sidor, 500 profilfrågor och 464 skriptfrågor med svaren från Norr i Rust. `blood\facit\rust` är ett litet program runt adblock-rust 0.14.0. `blood\facit\profil` bygger in Norrs egna källfiler oförändrade och svarar på frågor om profilen.

Genomgången startar det riktiga programmet med egna testprofiler och en server på datorn. Den klickar, skriver och läser sidorna som en människa gör. Där ingår också en sida som försöker styra Norr genom falska meddelanden. Annonsprovet läser av synligheten direkt när en ruta byter id eller stil, både med och utan skydd. Vid omstart väntar provet på att WebView2 släpper testporten. Den väntan ingår inte i prestandamätningen.

### Skillnader mot Rust

De här skillnaderna är kända och valda. Slumptesterna hoppar över 1–4 och räknar allt annat som fel.

1. **Ogiltiga värdnamn.** Ett värdnamn som kräver punycode och samtidigt har tecken som inte får finnas i ett värdnamn, till exempel `foo.baz[:å`, vägras i Blood. Rust godtar det. Webbmotorn skickar aldrig sådana adresser.
2. **Ovanliga reguljära uttryck.** Klasser i klasser (`[a[b]]`), mängdräkning (`&&`, `--`, `~~`) och ordgränserna `\<` och `\>` stöds inte. En sådan regel hoppas över. Ingen av de sex listorna använder dem.
3. **Regel som slutar med ett ensamt `\`.** Regeln är ogiltig i båda. I Rust slår den också ut en eller flera andra regler, beroende på var den hamnar. I Blood faller bara regeln själv bort.
4. **`,##.x:remove()`**, alltså en döljregel med en åtgärd och bara tomma adresser. Rust döljer `.x` överallt. Blood hoppar över regeln.
5. **Ordningen i CSS:en.** Blood kan skriva samma väljare i en annan ordning och utan dubbletter. Samma element döljs.
6. **Grekiskt sigma i slutet av ord.** Sökförslagen skiljer på `Σ` och `ς` i slutet av ett ord. Rust gör inte det.
7. **`secure_delete` saknas i databaspaketet.** Raderade rader kan ligga kvar i filen tills platsen används igen. Historik, session och privata domäner är krypterade i filen.
8. **Databasen är låst medan Norr-Blood är igång.** Ett annat program kan inte läsa den samtidigt. En profil kan alltså bara vara öppen i en Norr-Blood åt gången.
9. **Gamla profilformat importeras inte.** Norr i Rust kan läsa `settings.json` och `*.dpapi` från äldre versioner. Norr-Blood börjar med en egen tom profil och behöver det inte. Ett program läser inte heller det andras krypterade historik.
10. **Halva tecken i sparade skript.** Ett ensamt surrogatpar i JSON (`\ud800`) blir `�` i Blood. Rust vägrar hela skriptet.
12. **Granska öppnas i ett eget fönster** i stället för inuti Norr.
13. **Inga animationer** när flikar och paneler öppnas.
14. **Fel när något rensas visas.** Går det inte att ta bort den sparade sessionen eller hämtningslistan får du veta det. Rust säger inget.

### Kända svagheter

- Sidor utan egen bakgrundsfärg får mörk bakgrund i mörkt tema, och svart text syns då dåligt. Norr i Rust gör likadant, så det är inte ändrat här.
- Blood 0.0.28 är en tidig version och dess stöd för Windows är experimentellt. Använd inte Norr-Blood med riktiga konton.

### Licens

Filtermotorn bygger på adblock-rust och har därför licensen MPL 2.0, se `norr/filter/NOTICE.md`.

## Fas 1: kort svar

Det går att bygga ett skal i Blood runt WebView2. Porta i etapper och börja med filtermotorn. Om den inte ger samma svar som i dag, eller är tydligt långsammare, är det bättre att stanna där. Hela bedömningen står längst ned.

| | |
|---|---|
| Utgångspunkt | Norr 0.8.1 med Codex AI-assistent (första committen på `blood-port`) |
| Blood | `blood 0.0.28 (#905363dd, store vintage #b6a0044a)`, släppt 2026-12-30. Versionen är låst. |
| Byggverktyg | Clang och lld-link 23.1.7, Visual Studio 2026 (MSVC 14.52.37025), Windows SDK 10.0.26100.0 |
| WebView2 | Motor 159.0.4402.78, SDK 1.0.4370.26 |
| Mål | Windows 11 x64. Blood kallar själv sitt Windows-stöd experimentellt. |
| Webbmotor | WebView2. Den skrivs inte om. |

## Karta över Norr

Norr är ungefär 27 600 rader Rust i kärnan, varav 2 700 är integrationstester, och 600 rader i startprogrammet. Därtill kommer 9 000 rader JavaScript, CSS och HTML och 270 rader Slint. Det finns 159 tester, varav 11 bara körs på begäran. Låsfilen innehåller 515 Rust-paket.

| Del | Filer | Vad den gör |
|---|---|---|
| Startprogram | `launcher/` | Kontrollerar med SHA-256 att `norr_core.dll` är från samma bygge och laddar den. Startar fönster och WebView2 parallellt. |
| Fönster och meddelandeloop | `src/main.rs`, `shell.rs`, `shell/`, `motion.rs` | Win32-fönster, flikar som kan dras loss till egna fönster, aktivitetsfält och hopplista. |
| Utseende | `src/chrome.rs`, `popup.rs`, `interface/`, `ui/*.slint` | Flikrad och menyer ritas med Direct2D och DirectWrite. Navigeringsfält och sidofält ritas med Slint. |
| Webbmotor | `src/web.rs`, `web/`, `inspector.rs`, `downloads.rs` | WebView2 via COM: 23 olika händelser, bland annat stopp av nätverksanrop och meddelanden från JavaScript. |
| Annonsblockering | `src/blocker.rs`, `filters.rs`, `filters/` | Använder biblioteket adblock-rust. Listorna kompileras till ett binärt index vid bygget och vid uppdatering. |
| Skriptsystem | `src/scripts.rs`, `scripts/`, `panel/code.rs`, `assets/code*.js` | Rust-delen granskar mål, steg och behörighet. Editorn och körningen är JavaScript i en isolerad panel. |
| AI | `src/scripts/ai.rs`, `ai/local.rs`, `panel/assistant.rs` | Chatt med lokala modeller och API:er via WinHTTP. Avstängt som standard. |
| Profil | `src/database.rs`, `database/`, `disk.rs`, `navigation.rs`, `session.rs`, `history.rs`, `vault.rs` | SQLite på en egen tråd. Historik, session, nedladdningar och lösenord krypteras med Windows DPAPI. |
| Menysidor och paneler | `src/pages.rs`, `panel.rs`, `assets/` | Inställningar, bokmärken, historik med mera är lokala HTML-sidor. |
| Dra och släpp | `src/drop.rs`, `ui.rs` | Länkar, text och filer till adressfält, flikrad och bokmärkesrad (`IDropTarget`). |
| Chromecast | `src/chromecast.rs`, `chromecast/` | Hittar enheter med mDNS och styr dem över TLS. |
| Windows Hello | `src/hello.rs` | Upplåsning av lösenord och privata domäner (WinRT). |

**Trådar:** all WebView2 och allt gränssnitt ligger på en tråd. Bakgrundstrådar sköter disk, filteruppdatering, AI, Chromecast och Windows Hello, och svarar med fönstermeddelanden. Norr använder inte `async`.

**Osäker kod:** 366 rader i projektet nämner `unsafe`. Nästan alla är anrop till Windows och WebView2. Flest finns i `shell.rs`, `web.rs`, `main.rs` och `chrome.rs`.

**Bygget:** `build.rs` kompilerar Slint-filerna, Windows-resurserna (`rc.exe`) och filterindexet. `build.cmd` bygger och testar kärnan och startprogrammet i rätt ordning.

**Annat än Rust:** JavaScript, CSS, HTML, översättningar i JSON, Slint, SQL och PowerShell- och C#-skript för tester. Webbdelarna och SQL-schemat behålls oförändrade.

## Beroenden

"Finns" betyder att API:t står i signaturerna för Blood 0.0.28. Det är inte provkört på Windows.

| Rust-paket | Används till | I Blood | Förslag |
|---|---|---|---|
| `adblock` 0.14 | Filtermotorn | Saknas | Skriv en motor i Blood med samma svar. Se nedan. |
| `regex` (via adblock) | 30 av reglerna i listorna är reguljära uttryck | `pkg/regex` | Kontrollera att syntaxen räcker för reglerna. |
| `addr`, `psl` (via adblock) | Avgör vilken domän en adress hör till, t.ex. `example.co.uk` | Saknas | Bädda in samma version av Public Suffix List som data. |
| `url`, `idna` | Tolka adresser | `std.url`, med IDNA | Jämför mot Rust-versionen. Webbläsare tolkar adresser enligt WHATWG, och det är inte kontrollerat att `std.url` gör det. |
| `serde`, `serde_json` | JSON | `std.json` | Använd `std.json`. |
| `rusqlite` | Profilen | `pkg/bsqlite` | Osäkert val. `bsqlite` är en egen implementation av filformatet, inte SQLite. Alternativet är originalets C-kod via FFI. Testas bara mot kopior. |
| `base64` | Ikoner och meddelanden | `std.enc` | Använd `std.enc`. |
| `zeroize` | Rensar lösenord ur minnet | `std.crypto.Secret` | Kontrollera att minnet verkligen rensas. |
| `slint` | Navigeringsfält och sidofält | `pkg/ui` | `pkg/ui` ritar med Direct3D 12 och bygger på stora C-filer. Kräver `allow_ffi: true` och därmed ett godkännande. Alternativet är att rita som resten av Norr, med Direct2D. |
| `webview2-com`, `windows` | WebView2 och cirka 235 olika Windows-anrop | Saknas | Tunt skal i C. Se nedan. |
| `mdns-sd` | Hittar Chromecast | Saknas | Skjut upp Chromecast. |
| `native-tls`, `prost` | Styr Chromecast | `pkg/tls` (inte granskad), `pkg/proto` | Skjut upp. Använd inte `pkg/tls`. |
| WinHTTP (i `windows`) | Filterlistor och AI | Saknas | Behåll WinHTTP via FFI, så sköter Windows TLS. |
| DPAPI (i `windows`) | Kryptering av profilen | Saknas | Anropa Windows via FFI. Skriv ingen egen kryptering. |
| XPRESS (i `windows`) | Packar det inbyggda filterindexet | Saknas, men `std.compress` har Zstandard | Byt packningsformat. Det påverkar inte resultatet. |

## Svåra delar

### Filtermotorn

Det är här det mesta av arbetet i den första etappen ligger. Norrs egen kod är liten. Själva motorn är adblock-rust, ungefär 15 500 rader varav 3 400 är genererade. Alla delar behövs inte, eftersom Norr varken använder skriptersättning eller Apples regelformat.

De inbyggda listorna innehåller:

| | EasyList | EasyPrivacy |
|---|---:|---:|
| Nätverksregler | 60 381 | 56 342 |
| Undantag från nätverksregler | 754 | 866 |
| Regler som döljer element | 24 339 | 53 |
| Undantag från döljregler | 343 | 0 |
| Avancerade döljregler (`#?#`) | 301 | 0 |

Vanligast är alternativen `third-party`, `domain`, `script`, `image` och `popup`. Några få regler använder `badfilter`, `important`, `csp`, `redirect` och `rewrite`. Även hur de hanteras måste bli likadant.

Facit är adblock-rust 0.14.0. Båda motorerna ska ge samma svar på minst 100 000 adresser och samma CSS för döljreglerna.

### WebView2 och fönster

WebView2 styrs genom COM. Norr tar emot händelser genom att lämna över egna objekt som motorn anropar. Bloods dokumentation beskriver inget färdigt stöd för COM, och Bloods eget paket `pkg/ui` löser Windows-delen med C-filer.

Proven använder samma upplägg: ett tunt skal i C äger fönster, COM-objekt och meddelandeloop och gör om allt till enkla funktioner med UTF-8-text. Besluten, till exempel om en begäran ska stoppas, tas i Blood. Det fungerade. Skalet i provet är ungefär 370 rader och hanterar 3 av de 23 händelser som Norr använder, så det riktiga skalet blir betydligt större.

## Prov

Alla tre körs med `powershell -File blood\prov\prov.ps1`. Profilen är en ny tillfällig mapp varje gång.

| Prov | Resultat |
|---|---|
| a) `blood --version`, bygg och kör hello world | **Godkänt**, i en ny terminal. Release-bygget tog 1,3 sekunder och blev 108 kB. |
| b) Fönster med WebView2 som laddar en lokal HTML-fil | **Godkänt.** Å, ä, ö, japanska tecken och emoji visas rätt. |
| c) Meddelanden åt båda håll och stoppad nätverksbegäran | **Godkänt.** Sidan fick rätt svar från Blood. Två annonsanrop stoppades, och testserverns logg visar att de aldrig kom fram. Den tillåtna filen laddades. Ett meddelande med fel format avvisades. |

Motprov med fel port, saknad fil, ogiltig adress och omöjlig profilmapp gav tydliga fel utan krasch. Provprogrammet är 270 kB och använde ungefär 17 MB RAM, utöver WebView2:s egna processer. Det säger inget om hur mycket ett färdigt Norr-Blood använder.

### Det här visade proven också

- **Fel Visual Studio väljs.** Clang tar den installation som har högst versionsnummer. På den här datorn är det SQL Server Management Studio 21, som saknar C++. `blood\miljo.ps1` pekar ut rätt installation i det öppna fönstret och ändrar inget på datorn.
- **Ett fel i Blood stänger programmet.** Ett indexfel mitt i ett anrop från WebView2 avslutade hela programmet med kod 101 och tydlig felplats. I en webbläsare betyder det att alla flikar försvinner.
- **Minneskontrollen ASan fungerar bara delvis på Windows.** Ett program med bara Blood-kod gick att köra med ASan. `blood test --asan` misslyckades, och program med C-kod gick inte att länka. `blood test --guard` och `--release` fungerar. C-skalet måste därför testas med ASan för sig, utanför Blood.
- **WebView2-filerna** hämtas från datorns NuGet-cache med `blood\hamta-webview2.ps1` och läggs inte i git.

## Risker

1. **Blood ändras snabbt.** Fem versioner, 0.0.24 till 0.0.28, kom på fyra dagar, utan löfte om bakåtkompatibilitet. Vi låser versionen.
2. **Windows-stödet är experimentellt.** Enligt Bloods dokumentation är C-ABI-testerna och `pkg/ui` på Windows inte omkörda sedan kompilatorns lagring skrevs om.
3. **Ett fel i Blood-koden avslutar programmet.** Bekräftat i prov. Vanlig aritmetik och indexering stoppar vid fel, så allt från webben måste kontrolleras före tolkning och filtermotorn måste fuzztestas. Enligt dokumentationen returnerar ett Blood-bibliotek (DLL) noll i stället för att avsluta. Det är inte provat.
4. **FFI är betrodd kod.** Bloods ägandekontroll gäller inte på andra sidan gränsen, och ASan går inte att använda på hela programmet i Windows. Minne, livslängd och återanrop måste testas särskilt.
5. **Profilen.** Fel i databasdelen kan förstöra data. Norr-Blood får en egen profilmapp och öppnar aldrig den riktiga.
6. **Prestanda.** Filtermotorn körs för varje nätverksanrop. adblock-rust är hårt optimerad och läser ett färdigt index direkt från disk.
7. **Licens.** adblock-rust har licensen MPL 2.0. Blood-filer som bygger på dess kod måste ha samma licens. Norrs egen kod har alla rättigheter förbehållna.

## Föreslagen ordning

1. Filtermotor, med prestandatest direkt efteråt.
2. Inställningar och bokmärken.
3. Skriptsystemets kontroller. JavaScript-delen behålls.
4. Tunt skal för fönster och WebView2.
5. Flikar, adressfält och dra och släpp.
6. Menysidor och paneler.
7. Sist, och bara om resten håller: Chromecast, Windows Hello, inbäddade utvecklarverktyg och flikar som dras loss.

## Bedömning

**Rekommendation: porta i etapper, med ett tydligt vägval efter filtermotorn.**

| Del | Bedömning | Varför |
|---|---|---|
| Filtermotor | Porta först | Den går att jämföra svar för svar mot dagens motor. Den är också det största enskilda jobbet, och farten är okänd tills den är mätt. |
| Inställningar, bokmärken och skriptkontroller | Porta | Avgränsad logik med befintliga tester. Valet av databas måste provas först. |
| Fönster och WebView2 | Går, med ett C-skal | Bevisat i prov b och c. |
| Flikrad, menyer och dra och släpp | Går, men ger liten vinst | Det mesta är Windows-anrop som hamnar i C-skalet i stället för i Rust. |
| Chromecast och Windows Hello | Avråds i en första version | Kräver delar som saknas eller inte är granskade i Blood. |

**Vägvalet efter filtermotorn:**

- *Samma svar och jämförbar fart:* fortsätt med resten.
- *Samma svar men tydligt långsammare:* hitta orsaken innan något mer portas.
- *Går inte att få rätt:* stanna och behåll Rust.

**Ett mellanalternativ** är att behålla Norr i Rust och bara låta filtermotorn vara ett Blood-bibliotek. Det ger mindre arbete och lägre risk, men blir ingen webbläsare i Blood. Det är inte provat.

**Det här är inte bevisat ännu:** fart och minne i filtermotorn, många flikar samtidigt, långa körningar, databasen och om Bloods adresstolkning ger samma resultat som webbläsarens.

Norr-Blood är ett experiment och ska inte användas med riktiga konton.
