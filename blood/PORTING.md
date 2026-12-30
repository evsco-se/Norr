# Norr i Blood – analys och plan

**Status: utkast.** Kartläggningen är klar. Blood är inte installerat ännu, så de tre proven är inte körda och bedömningen längst ned är preliminär.

| | |
|---|---|
| Utgångspunkt | Norr 0.8.1 med Codex AI-assistent (första committen på `blood-port`) |
| Blood | 0.0.28, släppt 2026-12-30. Exakt utskrift från `blood --version` fylls i efter installationen. |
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
| `webview2-com`, `windows` | WebView2 och cirka 235 olika Windows-anrop | Saknas | Tunt skal i C++. Se nedan. |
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

WebView2 styrs genom COM. Norr tar emot händelser genom att lämna över egna objekt som motorn anropar. Blood kan anropa C-funktioner och lämna ut funktionspekare, men dokumentationen beskriver inget färdigt stöd för COM. Bloods eget paket `pkg/ui` löser Windows-delen med C-filer.

Förslaget är ett tunt C++-skal som äger fönster, COM-objekt och meddelandeloop och skickar enkla händelser till Blood. Besluten, till exempel om en begäran ska stoppas, tas i Blood. Prov b och c visar om det håller.

## Prov

| Prov | Resultat |
|---|---|
| a) `blood --version`, bygg och kör hello world | Inte kört. Väntar på installation. |
| b) Fönster med WebView2 som laddar en lokal HTML-fil | Inte kört |
| c) Meddelanden åt båda håll och stoppad nätverksbegäran | Inte kört |

## Risker

1. **Blood ändras snabbt.** Fem versioner, 0.0.24 till 0.0.28, kom på fyra dagar, utan löfte om bakåtkompatibilitet. Vi låser versionen.
2. **Windows-stödet är experimentellt.** Enligt Bloods dokumentation är C-ABI-testerna och `pkg/ui` på Windows inte omkörda sedan kompilatorns lagring skrevs om.
3. **Ett fel i Blood-koden avslutar programmet.** Vanlig aritmetik och indexering stoppar vid fel. Därför måste allt från webben kontrolleras före tolkning.
4. **FFI är betrodd kod.** Bloods ägandekontroll gäller inte på andra sidan gränsen. Minne, livslängd och återanrop testas särskilt.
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

## Preliminär bedömning

- **Filtermotor, inställningar, bokmärken och skriptkontroller:** rimligt att porta. De går att testa var för sig mot Rust-versionen.
- **Fönster och WebView2:** avgörs av prov b och c. Mycket kommer att ligga kvar i C++, så vinsten med Blood blir liten där.
- **Chromecast och Windows Hello:** avråds i en första version.

Den slutliga bedömningen skrivs när proven är körda.
