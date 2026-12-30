# Norr

Norr är en svensk webbläsare för Windows 11 x64, skriven i Rust. Slint ritar navigeringsfältet i båda fliklägena och det valfria sidofältet. Norr behåller sin befintliga flikrad i Win32-fönstret och använder WebView2 för att visa webbplatser. Norr har inbyggd annonsblockering, vilande flikar, inkognitoflikar och en redigerare för webbskript.

**Nytt i 0.8.1** · Flikarna visas som standard på en horisontell rad högst upp, med adressfältet direkt under. Det gäller både nya profiler och profiler från 0.8.0 när de öppnas första gången i 0.8.1. Vill du ha flikarna till vänster aktiverar du **Inställningar → Utseende → Lodräta flikar**. Då kan du fälla ihop och ut sidofältet med **Alt + Skift + B**. Norr kommer ihåg ditt val.

**Före uppgraderingen** · Stäng alla Norr-fönster och säkerhetskopiera hela profilmappen, normalt `%LOCALAPPDATA%\Norr`. Version 0.8.1 använder samma databasformat som 0.8.0. [Läs om profilen och migreringen](docs/guide.md#profil-och-begränsningar).

[Användarguide](docs/guide.md) · [Kortkommandon](docs/guide.md#kortkommandon) · [Säkerhet](SECURITY.md) · [Licenser](#licenser)

**English** · Norr starts in Swedish. Open **Inställningar → Utseende → Språk i Norr** to switch to English, German, Spanish or French. Open **About Norr → Licenses** for the offline notices. All rights to Norr’s original code are reserved. Third-party components retain their own licenses.

## Starta Norr

Packa upp Windows-paketet i en egen mapp och öppna `norr.exe`. Startprogrammet kontrollerar att `norr_core.dll` kommer från samma bygge. Behåll filerna tillsammans när du flyttar eller uppdaterar Norr.

Programmet behöver [WebView2 Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download) och [Visual C++ Runtime för x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist). Du behöver ingen API-nyckel för att bygga eller använda webbläsaren.

## Bygg från källkod

Installera Rust stable för `x86_64-pc-windows-msvc`, Visual Studios C++-verktyg för x64 och Windows SDK med `rc.exe`. Kör följande i PowerShell från projektroten.

```powershell
.\build.cmd
.\target\release\norr.exe
```

Första bygget hämtar Rust-paket enligt de två låsfilerna. `build.cmd` testar kärnan och startprogrammet, bygger dem i rätt ordning och kopierar licensfilerna till `target\release`. För ett Windows-paket behövs bara `norr.exe`, `norr_core.dll`, `LICENSE`, `THIRD-PARTY.txt` och undermappen `filters` med licenstexterna därifrån.

### Testa en ändring

Kör `.\build.cmd` efter en ändring. För ett separat test av bland annat historik, inkognitoläge och licenssidan, kör följande i en x64 Developer PowerShell med WebView2 installerat.

```powershell
cargo test --locked browsing_smoke -- --ignored --nocapture
```

Testet använder en tillfällig profil under `target`. [Guiden](docs/guide.md#bygg-från-källkod) beskriver de övriga integrationstesterna.

## Projektet

| Sökväg | Innehåll |
| --- | --- |
| `src/` | Fönster, flikar, profil, nätverksfilter och WebView2 |
| `ui/`, `src/interface/` | Slint-komponenter, designvärden, geometri och rendering |
| `src/database/` | SQLite via rusqlite, migreringar och profilfrågor |
| `launcher/` | Startprogrammet som kontrollerar och laddar kärnan |
| `assets/` | Norrs interna sidor, ikoner och skript |
| `filters/` | EasyList, EasyPrivacy och koden som bygger filterindexet |
| `scripts/` | Uppdatering av filterlistor och kontroll inför Git-överföring |
| `tests/windows/`, `bench/` | Windows-tester och lokala prestandamätningar |

## Profil och nycklar

**[AI-assistenten](docs/guide.md#ai-assistent)** är avstängd från början. Slå på den under **Inställningar → AI i Norr** och öppna med **Ctrl + Skift + A**. Du kan sammanfatta en sida, beskriva en uppgift eller spela in steg för ett återanvändbart webbskript. Granska bilagan före sändning och stegen före körning. Assistenten och kodredigeraren delar anslutningar för lokala modeller och API:er. [Norrs skriptguide](skills/norr-webbskript/SKILL.md) byggs in i programmet.

Norr använder `%LOCALAPPDATA%\Norr` som standard. Om du anger `NORR_PROFILE`, välj en mapp utanför projektet. För valfri [AI-chatt](docs/guide.md#ai-chatt) kan du använda en lokal modell eller ange en nyckel i programmets inställningar för tjänsten. Håll profiler, nycklar, chattar och mätresultat utanför Git. [Kontrollera ändringarna före överföring](SECURITY.md#före-överföring).

## Licenser

Alla rättigheter till Norrs egen kod är förbehållna rättighetsinnehavarna. Se [LICENSE](LICENSE). Tredjepartskomponenter och filter behåller sina egna villkor.

- [THIRD-PARTY.txt](THIRD-PARTY.txt) innehåller paketversioner, källor och licenstexter för kärnan och startprogrammet.
- [EasyList, EasyPrivacy och filterindexet](filters/NOTICE.md) distribueras under CC BY-SA 3.0. Filtermotorn adblock-rust används under MPL 2.0.

I Norr kan du läsa licenserna utan internetanslutning via **Om Norr → Licenser** eller `norr://om#licenser`.
