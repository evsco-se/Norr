# Norr – användarguide

Norr är en svensk webbläsare för Windows 11 x64. Slint ritar navigeringsfältet i båda fliklägena och det valfria sidofältet. Norr behåller sin befintliga horisontella flikrad i Win32-fönstret. [Microsoft Edge WebView2](https://developer.microsoft.com/en-us/microsoft-edge/webview2/) visar webbplatserna. [Braves adblock-rust](https://github.com/brave/adblock-rust) filtrerar annonser och spårning med EasyList och EasyPrivacy.

## Kom igång

**Innan du uppgraderar till 0.8.1** stänger du alla Norr-fönster och säkerhetskopierar hela profilmappen, normalt `%LOCALAPPDATA%\Norr`. Version 0.8.1 använder samma databasformat som 0.8.0.

Packa upp hela zip-filen i en egen mapp och dubbelklicka på **norr.exe**. Låt **norr_core.dll** från samma bygge ligga bredvid startprogrammet. Norr ändrar inte Windows standardwebbläsare.

## Flikraden och sidofältet i 0.8.1

Som standard visas flikarna på en horisontell rad högst upp i fönstret, med adressfältet direkt under. Även profiler från 0.8.0 får den här layouten första gången de öppnas i 0.8.1. Ändringen görs bara en gång.

Vill du ha flikarna i ett sidofält till vänster väljer du **Inställningar → Utseende → Lodräta flikar**. I det läget kan du fälla ihop sidofältet till en smal ikonlist eller visa fliknamnen igen med **Alt + Skift + B** eller knappen högst upp. I smala fönster visas ikoner automatiskt. Rulla i listan för att se fler flikar. Knappen ovanför listan visar alla flikar. Stäng av **Lodräta flikar** för att återgå till flikraden.

Under **Inställningar → Utseende** kan du också byta accentfärg och slå på eller av genomskinliga ytor. Norr anpassar färgens ljushet till temat.

## Startsidan och flikarna vid start

Öppna en ny flik med **Ctrl + T** och välj **Anpassa** nere till höger. Prova en bakgrund eller en egen färg, visa eller dölj logotypen, sökfältet och snabblänkarna. Under **Mina länkar** kan du lägga till, ändra, ordna och ta bort upp till tio länkar. **Spara** gäller alla vanliga nya flikar i profilen. **Avbryt** lämnar allt som det var. Välj **Återställ** och sedan **Spara** för att få tillbaka Norrs ursprungliga sida. Inkognitoflikar har en egen sida utan dina länkar.

Öppna **Inställningar → Start och startsida** med **Ctrl + ,** eller följ länken i panelen **Anpassa**. Under **När Norr startar** finns fyra val.

- **Öppna startsidan** använder adressen för hemknappen. Lämna adressen tom för att visa Norrs egen sida.
- **Fortsätt där jag slutade** återställer den senaste vanliga sessionen.
- **Öppna en ny flik** visar alltid Norrs egen sida, även om hemknappen har en annan adress.
- **Öppna valda sidor** öppnar upp till 20 webbadresser i den ordning du väljer. Den första fliken blir aktiv. Lägg till adresser en i taget eller välj **Använd öppna flikar** för att hämta vanliga webbsidor från det här fönstret. Fästa flikar, inkognitoflikar och interna sidor tas inte med. Om listan är tom visas Norrs egen sida.

Fästa flikar visas först. En fäst sida som finns i listan öppnas bara en gång. Startlistan gäller när Norr startas på vanligt sätt. En länk som du öppnar utifrån, ett nytt fönster eller en inkognitostart öppnar inte hela listan. Egna länkar och startadresser som du själv lägger till sparas i profilens lokala SQLite-databas.

In English, open a new tab and select **Customize**. Choose what opens at launch under **Settings → Startup and home page → When Norr starts**.

## Tema och språk

Öppna **Inställningar → Utseende**. Välj **Ljust** eller **Mörkt** under **Tema i Norr** och välj **Svenska**, **English**, **Deutsch**, **Español** eller **Français** under **Språk i Norr**. Ändringarna sparas i profilen. Grundinställningen är mörkt tema och svenska. Färgvalet för webbplatser styrs separat. En webbplats bestämmer själv hur den visar sitt innehåll.

In English, open **Inställningar → Utseende → Språk i Norr** and select **English**. In **Settings → Appearance**, set **Browser theme** to **Light** or **Dark**.

## Flytta flikar mellan fönster

Dra en flik utanför sidofältet eller flikraden och förbi bokmärkesfältet. Håll kvar musknappen så följer ett helt fönster med pekaren. En inläst sida behåller historik, rullningsläge och formulär. Inkognitoflikar förblir privata. En återställd flik som ännu inte laddats öppnas när du släpper. Du kan också högerklicka och välja **Flytta flik till eget fönster**.

Dra tillbaka fliken till sidofältet eller den synliga flikraden i ett annat Norr-fönster. Släpp vid markeringen för att infoga fliken. Den blir aktiv och ett tomt källfönster stängs automatiskt. Fästa flikar stannar bland andra fästa flikar.

- Dra längs raden för att sortera om flikar. Tryck **Esc** för att avbryta. Drar du den enda fliken flyttas det befintliga fönstret.
- Animationerna följer Windows inställning för animationseffekter.
- Med **Ctrl+N** får du ett nytt fönster i samma webbläsarprocess. Du kan flytta flikar mellan dessa fönster och fönster som öppnats med snabbvalen i Start. Fönster som körs i separata processer, till exempel med annan profil eller startade med både `--new-window` och en adress, kan inte ta emot fliken.
- Vid sessionsåterställning öppnas sparade vanliga flikar tillsammans i ett fönster.

## Genvägar i Windows

Låt den uppackade mappen ligga kvar där du vill använda programmet. Vid vanlig start skapar Norr en genväg för den aktuella användaren och registrerar fem snabbval i Windows. Högerklicka på Norr i Start-menyn eller aktivitetsfältet.

| Snabbval | Argument |
|---|---|
| Nytt fönster | `--new-window` |
| Nytt inkognitofönster | `--incognito` |
| Bokmärken | `--bookmarks` |
| Historik | `--history` |
| Inställningar | `--settings` |

Norr publicerar inga besökta webbadresser i den här listan. Om en äldre genväg med annat program-id redan finns behålls den. Leta då efter **Norr webbläsare**. Om en tidigare fäst ikon leder till en äldre version kan du lossa den och fästa den nya genvägen. Windows kan begränsa visningen av snabbval genom sina egna inställningar.

För att uppdatera en tidigare Norr-genväg till den här versionen och registrera menyn utan att öppna ett fönster kan du köra `.\norr.exe --register-start-menu` i programmappen. En start med `NORR_PROFILE` satt lämnar menyn och genvägarna orörda.

## Använda Norr

Skriv en webbadress eller sök i adressfältet eller på startsidan. Sökningar skickas till den sökmotor du har valt i inställningarna, från början DuckDuckGo. Ett domännamn utan protokoll öppnas med HTTPS. Norr använder HTTP för lokala adresser som `localhost:8080`. Kommandot `Norr.exe https://example.com/` öppnar sidan i det fönster som redan är igång. Med `--new-window` öppnas ett nytt fönster.

- **Mittklick (musknapp 3)** på Bakåt, Framåt, Läs in igen eller Startsida öppnar sidan i en ny bakgrundsflik. Det fungerar också på länkar och bokmärken. Håll ned Skift samtidigt för att växla till den nya fliken. Mittklicka på en flik för att stänga den eller på Norrs ikon i Windows aktivitetsfält för att öppna ett nytt fönster.
- **Skölden** visar antalet blockerade nätverksanrop på sidan. Klicka på skölden och välj skyddet för webbplatsen för att pausa det. Fliken läses om. Välj samma rad igen för att återaktivera skyddet. Undantaget gäller exakt värdnamn och sparas lokalt.
- **Bokmärkesfältet** visar bokmärken och mappar under adressfältet. Dra länkar, flikar eller ikonen i adressfältet dit för att spara, och dra bokmärken för att ändra ordningen. Högerklicka för att redigera. **Ctrl + Skift + B** visar eller döljer fältet.
- **Dra och släpp:** dra en länk, markerad text eller en fil till adressfältet för att öppna den, eller till flikraden för en ny flik. Dra flikar för att flytta dem.
- **Högerklicka på en flik** för att fästa, duplicera eller stänga av ljudet, eller för att stänga andra flikar. Fästa flikar öppnas igen nästa gång Norr startar.
- **Adressfältet** föreslår sidor ur historiken och bokmärkena medan du skriver. Allt söks på datorn och inget skickas förrän du trycker Enter.
- **Stjärnan** sparar sidan och öppnar en redigerare för namn, adress och mapp. Klicka igen för att ändra ett befintligt bokmärke. **Ta bort** följs av en knapp för att ångra.
- **Bokmärken** öppnas som en egen sida med knappen till höger om skölden. Sök, filtrera på mapp, dra rader för att ändra ordningen eller släpp dem på en mapp. Mittklick eller Ctrl+klick öppnar i en ny flik.
- **Webbplatsikoner** visas i flikarna, fliklistan, bokmärkena och sköldmenyn. Öppna ett äldre bokmärke en gång för att hämta ikonen. Om webbplatsen saknar ikon visas en standardsymbol.
- **Vilande flikar** pausas normalt efter 30 sekunder i bakgrunden. Under **Inställningar → Prestanda** kan du ändra tiden eller stänga av viloläget. Norr försöker upptäcka ändrade formulär, uppspelning och samtal även i inbäddade ramar. Formulärvärden skickas aldrig från sidan för den här kontrollen. Efter redigering eller ett anrop till kameran, mikrofonen eller WebRTC kan fliken förbli aktiv tills du öppnar en ny sida.
- **Frigör minne vid minnesbrist** låter Norr ladda ur en vilande flik som har varit inaktiv i minst 30 sekunder när Windows får ont om minne. Du kan också ställa in en separat tidsgräns. Båda kräver att viloläget är på. Inkognitoflikar och interna sidor laddas aldrig ur. En vilande flik återupptas där du var, men en urladdad flik läses in på nytt när du väljer den. Rullningsläge och annan tillfällig information kan då försvinna.
- **Hämtade filer** öppnas med nedåtpilen. Sidan visar förlopp och låter dig öppna filen, visa den i mappen eller avbryta.
- **Granska** öppnar utvecklarverktygen i en panel till höger i den aktuella fliken. Högerklicka på ett element och välj **Granska** för att markera det. Dra i panelens vänsterkant för att ändra bredden. Knappen bredvid krysset öppnar verktygen i ett eget fönster.
- **Visa sidans källkod** i menyn med tre punkter eller **Ctrl + U** öppnar källkoden i en ny flik med radnummer och färgmarkering. Markera **Radbyte** för att läsa långa rader. WebView2 kan hämta sidan på nytt. Använd **Granska** om du vill se hur skript har ändrat sidan efter inläsningen.

## Inställningar och egna sidor

Välj **Om Norr** i menyn med tre punkter eller skriv `norr://om` i adressfältet. På sidan visas programversionen och versionen av WebView2. Öppna en rad under **Licenser** för att läsa villkoren. Under **Alla tredjepartskomponenter** kan du söka efter ett paket eller en licens. Du kan också gå via **Inställningar → Om Norr → Visa licenser**.

Tryck **Ctrl + ,** eller välj **Inställningar** i menyn med tre punkter. Inställningar, annonsblockering, bokmärken, historik, hämtade filer, lösenord, alltid inkognito och skript är vanliga flikar med adresser som `norr://installningar`. Bara Norr kan öppna de här sidorna med behörighet att ändra något. En webbplats får aldrig den behörigheten.

Du kan bland annat välja sökmotor, startsida, om flikar ska återställas, standardzoom, hämtningsmapp och vad webbplatser får använda. Under **Importera bokmärken** hämtar Norr bokmärken från Chrome, Brave eller Edge utan att ändra dem. **Rensa webbläsardata** tar bort historik, cookies och cachade filer för en vald tidsperiod.

Norr sparar öppna flikar och upp till 15 nyligen stängda flikar krypterat i `norr.sqlite3`. **Ctrl + Skift + T** öppnar den senast stängda sidan även efter en omstart. Bakgrundsflikar i startlistan och återställda flikar läses in först när du väljer dem. Inkognitoflikar sparas aldrig.

## Historik

Tryck **Ctrl + H** eller välj **Historik** i menyn med tre punkter. Sidan öppnas i en egen flik. Sök på sidtitel eller adress. Klicka på en träff för att öppna den, använd mittklick för en bakgrundsflik eller papperskorgen för att ta bort adressen ur Norrs lista. Norr visar det senaste besöket per adress och sparar upp till 1 000 unika adresser från vanliga flikar.

**Rensa → Rensa allt** tömmer Norrs historik och listan över nyligen stängda flikar i profilen. Norr ber även WebView2 att rensa webbhistoriken i den vanliga profilen. Öppna flikar behåller sina bakåt- och framåtknappar. Cookies, annan webbplatsdata, bokmärken och hämtade filer finns kvar.

## Inkognito

Tryck **Ctrl + Skift + N** eller välj **Ny inkognitoflik**. Ett turkost lås på fliken och texten **Inkognito** i adressfältet visar när du surfar privat. Länkar från privata flikar öppnas också privat. **Ctrl + T** öppnar en vanlig flik.

Privata flikar använder [WebView2:s InPrivate-läge](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controlleroptions). De delar cookies och webbplatsdata med varandra, separat från vanliga flikar. Stäng alla inkognitoflikar för att avsluta den privata sessionen. Norr sparar inte de här besöken i historiken eller bland nyligen stängda flikar. Ändringar av sköldens webbplatsundantag i inkognito gäller tillfälligt. I en inkognitoflik öppnar stjärnan din bokmärkessida utan att spara den privata adressen. Filer som du hämtar finns kvar i den mapp du valt. Privata hämtningar skrivs aldrig till Norrs hämtningshistorik. Inkognito gör dig inte anonym för webbplatsen eller nätverket.

### Öppna vissa domäner privat varje gång

1. Öppna **Inställningar**, välj **Alltid inkognito** i listan till vänster och sedan **Lås upp med Windows Hello**.
2. Skriv till exempel `exempel.se` eller klistra in en webbadress och välj **Lägg till**. Norr använder bara värdnamnet. Regeln gäller även underdomäner som `konto.exempel.se` och alla portar. Om du bara lägger till `konto.exempel.se` påverkas inte `exempel.se`.
3. Välj **Lås** eller lämna menyn. Listan låses också efter en minut utan ändringar. Reglerna fortsätter gälla när listan är låst. För att ta bort en regel låser du upp listan och väljer papperskorgen.

Nästa gång du öppnar en matchande adress från en vanlig flik öppnas en ny inkognitoflik. Redan öppna sidor fortsätter i sitt nuvarande läge. Tidigare träffar tas bort ur Norrs besökslista. Använd **Rensa allt** för att även rensa WebView2:s äldre webbhistorik. Regeln gäller adresser som öppnas som huvudsida. Den ger inget allmänt skydd mot nätverksanrop från andra sidor. Norr överför bara adressen till den nya fliken. Öppna därför formulär och inloggningsflöden i inkognito från början om de skickar uppgifter till en listad domän.

Adresser och sidtitlar i historiken samt domänlistan i `private-domains.dpapi` krypteras lokalt med [Windows DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) för ditt Windows-konto. Windows Hello krävs för att visa och ändra listan i Norr. Andra program under samma konto kan komma åt filerna. Det går också att sluta sig till en regel genom att öppna en adress och se om fliken blir privat. Om Norr inte kan läsa en befintlig lista går webbplatser till inkognito tills listan kan läsas igen.

## Bild-i-bild och casting

Starta videon och tryck **Alt + P** eller välj **Bild-i-bild** i menyn med tre punkter. Videon öppnas i ett flyttbart fönster som ligger kvar när du byter flik. Tryck **Alt + P** igen i ursprungsfliken för att stänga det. Om sidan har flera videor kan du peka på önskad video när du trycker på tangenterna. Annars prioriterar Norr en video som spelas upp.

Norr söker efter HTML-video på alla webbplatser, även i inbäddade spelare. Ibland behöver du bekräfta med ett klick på knappen i spelaren. Webbplatsens behörigheter, skyddat innehåll och spelare som ritar video utan ett tillgängligt videoelement kan begränsa stödet.

### Casta till Chromecast

1. Öppna en YouTube-video eller starta en video på en annan webbplats.
2. Välj **⋯ → Casta** i Norr. Under **Chromecast** söker Norr efter videomottagare på det lokala nätverket i ungefär fyra sekunder. Inget börjar spelas på tv:n under sökningen.
3. Välj din tv i listan. Det kan avbryta det som redan visas på tv:n. Bekräfta på tv:n om den frågar. Norr väntar på att mottagaren ska bekräfta uppspelningen innan videon pausas på datorn.
4. Öppna samma meny för att pausa, fortsätta eller välja **Sluta casta**. Mottagaren spelar själv upp videon och kan fortsätta även om du stänger Norr.

Om listan är tom, kontrollera att datorn och Chromecast finns på samma lokala nätverk. Klicka på den runda pilen för att söka igen. Om nätverket blockerar automatisk sökning via mDNS kan du välja **Ange IP-adress manuellt** och fylla i enhetens lokala IPv4-adress. Norr ansluter då på port 8009.

För YouTube använder Norr mottagarens YouTube-app och skickar video-id och starttid via [YouTube Lounge](https://github.com/desvaters/ytlounge). Gränssnittet är inofficiellt och kan ändras. Tv:ns konto och åtkomst avgör om videon kan spelas. För andra spelare skickas den direkta videolänken till [Google Casts standardmottagare](https://developers.google.com/cast/docs/web_receiver). Mottagaren måste kunna öppna länken och stödja [videoformatet](https://developers.google.com/cast/docs/media). Lokala `blob:`-adresser, kopieringsskydd och krav på inloggning kan hindra direktuppspelning.

Använd bara mottagare du känner igen på ett nätverk du litar på. Cast-anslutningen använder TLS men Norr verifierar inte enhetens identitet. Videolänkar kan innehålla tillfälliga åtkomstuppgifter. Norr skickar inga kakor eller sparade lösenord till mottagaren. Även från en inkognitoflik kan en visning synas i tv:ns historik.

Under **Andra sätt att dela** öppnar **Spelarens enhetslista** webbspelarens egen väljare när [Remote Playback](https://developer.mozilla.org/en-US/docs/Web/API/RemotePlayback/prompt) stöds. **Casta skärmen med Windows** öppnar enhetslistan för trådlösa skärmar med **Win + K**. Hela skärmen kan då visas. Norr växlar aldrig automatiskt från video till skärmdelning.

## Lösenord

Öppna **Lösenord** i menyn med tre punkter. Välj **Lägg till**, kontrollera webbplatsen och skriv in dina uppgifter. Du kan också skapa ett slumpmässigt lösenord på 24 tecken. Norr ändrar inte lösenordet på själva webbplatsen. Spara det där också om du registrerar dig eller byter lösenord.

Öppna inloggningssidan och välj **Fyll i** vid rätt konto. Kontrollera adressen innan du bekräftar. Norr fyller bara i på samma HTTPS-webbplats, inklusive värdnamn och port, och skickar aldrig in formuläret åt dig. Huvudsidan måste ha ett synligt lösenordsfält för inloggning. Inbäddade formulär, registrering, formulär som skickar till en annan webbplats eller formulär utan POST stöds inte.

Pennan öppnar redigering och borttagning. **Visa med Windows Hello** kräver [verifiering i Windows](https://learn.microsoft.com/en-us/windows/win32/api/userconsentverifierinterop/nf-userconsentverifierinterop-iuserconsentverifierinterop-requestverificationforwindowasync) och döljer lösenordet igen efter 15 sekunder. Utan tillgänglig verifiering kan du fortfarande fylla i, ersätta eller ta bort en inloggning.

Norr krypterar webbplatser, användarnamn och lösenord i `passwords.dpapi` i din profil med [Windows DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata). Valvet är knutet till ditt Windows-konto. Räkna inte med att kunna flytta filen till en annan dator. Det finns ingen molnbackup eller separat huvudnyckel. Den som har tillgång till din upplåsta session kan använda ifyllning. Program som körs under samma konto kan också läsa krypterade uppgifter via Windows. När du fyller i kan webbplatsen läsa fälten.

## AI-assistent

AI är avstängt från början, även när du öppnar en befintlig profil. Välj **Inställningar → AI i Norr → Aktivera AI-assistenten**. Öppna sedan **AI-assistent** i menyn med tre punkter eller tryck **Ctrl + Skift + A**. Du kan dra i panelens vänsterkant för att ändra bredd.

Välj **Leverantör och modell**. Assistenten och [AI-chatten i kodredigeraren](#ai-chatt) delar modellval, anslutningar och chatthistorik. Du kan använda **Ollama** eller **LM Studio** på datorn, en förinställd tjänst eller **Eget API**. [Läs om lokala modeller](#installera-lokala-modeller). Du kan också spela in och redigera steg utan att välja modell.

| Jag vill | Gör så här |
|---|---|
| Ställa en fråga | Skriv i chatten och tryck **Enter**. En vanlig fråga bifogar ingen ny information från sidan. |
| Sammanfatta eller fråga om sidan | Välj **Sammanfatta sidan**. Öppna bilagan **Sidtext** och kontrollera utdraget. Behåll frågan eller skriv till exempel ”Vilka datum nämns?” och skicka. |
| Utföra en uppgift | Välj **Utför uppgift**. Granska **Sidans mål**, beskriv uppgiften och skicka. Prova ”Skriv Lund i sökfältet och klicka på Visa fler” på en sida med de kontrollerna. |
| Återanvända något jag gör | Välj **Spela in**, använd sidan och välj **Stoppa inspelning**. Granska bilagan. Skicka den med en beskrivning av vad skriptet ska göra eller välj **Redigera utan AI**. |

### Granska och köra steg

Välj **Granska steg** när du får ett förslag. Fyll i värden som saknas och kontrollera varje mål med **Testa mål**. Välj **Kör** för att utföra stegen i ordning. Klick och inmatning kan ändra webbplatsens innehåll. Välj **Spara** för att kunna köra skriptet igen på samma webbplats via **Ctrl + Skift + K → Bibliotek**. Sparade stegskript fungerar även när AI är avstängt. Skript och värden i dem sparas i klartext. Skriv aldrig in lösenord, nycklar eller engångskoder.

Modellen kan välja bland de numrerade målen i den aktuella bilagan. Du får granska stegen innan något körs. Om modellen behöver ett förtydligande, välj **Utför uppgift** igen och beskriv hela uppgiften med den nya bilagan. Du kan bara öppna ett förslag som steg i den aktuella panelen på samma sidladdning. Spara det innan du byter flik eller laddar om. För mer avancerade skript kan du använda [JavaScript-redigeraren](#webbskript).

### Vad följer med till modellen?

- **Sidtext** innehåller upp till 12 000 tecken synlig text från huvudinnehållet eller sidan. Formulär, redigerbara fält och inbäddade ramar hoppas över. En lång sida kan bli avkortad.
- **Sidans mål** innehåller upp till 50 tillgängliga knappar, fält, rullistor och rubriker med etiketter och elementväljare. Länkar, skicka-knappar och vissa känsliga kontroller är spärrade.
- **Inspelning** registrerar åtgärdstyp och elementväljare för klick, textfält och rullistor i huvuddokumentet. Inmatade värden och val i rullistor utelämnas. Inspelningen stannar efter 30 steg eller tre minuter. **Avbryt**, en ny sidladdning eller stängd panel avbryter inspelningen.

Även synlig text, etiketter och elementnamn kan innehålla privata uppgifter. **Kontrollera bilagan och mottagaren innan du skickar.** Att läsa sidan eller spela in steg startar inget modellanrop. När du skickar följer tidigare meddelanden med bilagor i samma chatt med. Börja med **Ny chatt** för att hålla uppgifter isär. En extern tjänst kan spara uppgifterna även om du surfar inkognito.

Slå av reglaget för att stoppa inspelningen, stänga assistenten och spärra nya AI-anrop, även i redigeraren och via `ai.ask`. En tjänst kan fortsätta behandla det som redan skickats. Sparade chattar, nycklar och lokala modeller finns kvar. Hantera dem i chatten respektive modellprogrammet.

[Norrs skriptguide](../skills/norr-webbskript/SKILL.md) innehåller instruktionerna som följer med modellen vid skriptfrågor. [Stegskript](../skills/norr-webbskript/references/steg.md) beskriver svar från inspelningar och textuppdrag. [JavaScript](../skills/norr-webbskript/references/javascript.md) beskriver kodredigerarens funktioner. Ändringar i filerna blir tillgängliga när du bygger om Norr.

## Webbskript

Öppna en webbplats och tryck **Ctrl + Skift + K**. Kodredigeraren öppnas direkt till höger om sidan och tar hela höjden under verktygsfältet. Dra i panelens vänsterkant för att ändra bredd. Dra i skiljelinjen under koden för att justera verktygens höjd. Sidan går att använda samtidigt.

### Bygg med block

Fliken **Block** skriver vanlig JavaScript åt dig. Välj en typ, fyll i fälten och tryck **Infoga**. Koden visas innan den infogas och du kan ändra allt efteråt.

| Typ | Exempel på block |
|---|---|
| Mål | Peka på sidan och läs, klicka, fyll i eller hämta en hel tabell |
| Loop | Ett antal varv, varje element, varje rad, tills något syns eller så länge det finns kvar |
| Villkor | Om något finns, om en text innehåller ett ord, fortsätt trots fel, egen funktion |
| GUI | Formulär med egna fält, meddelanden och en förloppsstapel |
| Filer | Läs CSV från Excel, JSON eller text och spara resultatet |
| Tid | Pausa, vänta på ett element eller upprepa med jämna mellanrum |

När du infogar en loop eller ett villkor markeras raden `// Din kod här`. Nästa block hamnar där, så du kan bygga block i block. Markera egen kod och välj **Lägg runt markerad kod** för att till exempel lägga en loop runt den.

Nya block läggs till i listan `codeBlockList` i `assets/code-blocks.js`. Ett block är ett namn, några fält och en funktion som returnerar koden.

### JavaScript

Testa startkoden med **Kör** eller tryck **+** för att börja med en tom fil. Skriv `page.` eller tryck **Ctrl + Mellanslag** för kodförslag. Välj med piltangenterna och tryck Enter eller Tab. **Ctrl + Enter** kör koden, **Stoppa** avbryter och **Ctrl + S** sparar den på den aktuella webbplatsen. Spara innan du stänger panelen eller byter flik.

| Verktyg | Så använder du det |
|---|---|
| Konsol | Följ utskrifter från `log` och läs felmeddelanden. |
| Element | Tryck **Välj element** och peka på sidan. Välj åtgärd, granska kodraden och tryck **Infoga**. |
| Block | Bygg kod med färdiga delar, se ovan. |
| Funktioner | Sök bland inbyggda funktioner. Klicka på en rad för att infoga ett anrop. |
| Exempel | Sök bland 17 kodexempel. Prova `for`, `GUI` eller `JSON` och välj **Infoga**. |
| AI-chatt | När AI är aktiverat kan du välja leverantör, ställa följdfrågor och infoga granskade kodblock. |

Det här skriptet visar hur många synliga rubriker som innehåller ditt sökord.

```js
const svar = await gui.show({
  title: "Sök i rubriker",
  input: "Ange ett sökord",
  buttons: ["Sök", "Avbryt"]
});
if (svar.button === "Sök") {
  const träffar = [];
  for (const rad of await page.all("h1, h2, h3")) {
    if (rad.text.toLowerCase().includes(svar.input.toLowerCase())) {
      träffar.push(rad.text);
    }
  }
  log(träffar);
  await gui.show({title: "Resultat", text: träffar.length + " träffar"});
}
```

Koden körs som en asynkron JavaScript-funktion i en separat Web Worker. Den är knuten till flikens aktuella dokument, protokoll, värd och port. En ny sidladdning eller en timmes körning avslutar den. Du har JavaScripts funktioner, klasser, loopar, arrayer, JSON och asynkrona anrop. Använd funktionerna nedan för att nå webbsidan och Norr. Skriv `await` före anropen utom `log`.

| Anrop | Resultat |
|---|---|
| `page.one("h1")`, `page.all("a[href]")` | Första synliga träffen eller `null`, respektive högst 100 träffar. Varje träff innehåller `tag`, `id`, `text` och `href`. |
| `page.exists("#a")`, `page.count("h2")`, `page.texts("h2")` | Finns målet, antal träffar respektive texterna som en lista. |
| `page.table("#priser")` | En tabell som en lista med objekt. Rubrikraden ger namnen. |
| `page.title()`, `page.wait("#resultat", 5000)` | Sidtitel eller väntan på ett synligt element. |
| `page.click("#visa-mer")`, `page.fill("#ort", "Lund")`, `page.select("#stad", "Lund")` | Klicka, skriv text eller välj alternativ. Använd ett unikt mål. |
| `page.highlight("h1")`, `page.scroll("main")` | Markera eller rulla till elementet. |
| `gui.show({title, text, buttons, input, position})`, `gui.close()` | Visa eller ta bort en flyttbar ruta. Utan knappar fortsätter koden direkt. Med knappar får du tillbaka `{button, input}`. |
| `gui.form({title, text, fields, buttons})` | Formulär med högst tolv fält av typen `text`, `number`, `checkbox`, `select` eller `textarea`. Ger `{button, values}`. |
| `gui.progress(text, värde, max)` | Visa eller uppdatera en förloppsstapel. |
| `file.readCSV()`, `file.save("namn.csv", rader)` | Läs CSV till objekt, eller spara en lista eller text som CSV, JSON eller TXT. Du väljer fil och plats varje gång. |
| `file.readText()`, `file.readJSON()` | Välj en UTF-8-fil på högst 1 MB per anrop. Du kan läsa exempelvis text, CSV och JSON. |
| `log(värde)`, `sleep(500)` | Skriv i panelens logg eller vänta ett antal millisekunder. |
| `ai.ask(fråga)` | Förhandsgranska en fråga, godkänn sändning och få ett textsvar. |

Använd enkla CSS-väljare. Direkta anrop till sidans `window` och `document` saknas i arbetstråden. Lösenordsfält och vissa känsliga åtgärder är spärrade. En sida kan läsa eller ändra innehållet i en ruta som visas på sidan. Kör bara kod du förstår och välj bara filer som den får använda. **Skript sparas i klartext i `scripts.json`. Lägg aldrig in lösenord eller nycklar i koden.**

### AI-chatt

Aktivera först [AI i Norr](#ai-assistent). Tryck **Ctrl + Skift + K** och öppna **AI-chatt** i JavaScript-redigeraren. Dra i kanten ovanför flikarna eller maximera chatten med hörnikonen. Klicka på modellnamnet under textrutan för att söka bland leverantörer, hämtade modeller och tidigare val. Använd piltangenterna och Enter för att välja.

1. För lokal körning väljer du **Installera lokal modell** eller nedladdningspilen i chattens rubrikrad. Följ [guiden för lokala modeller](#installera-lokala-modeller) nedan. Har du redan en modell kan du välja den direkt med **Använd**.
2. För en molntjänst väljer du [OpenAI](https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create), [Anthropic Claude](https://platform.claude.com/docs/en/api/messages/create), [Google Gemini](https://ai.google.dev/gemini-api/docs/openai) eller [OpenRouter](https://openrouter.ai/docs/api/reference/overview) och anger en API-nyckel. Med **Eget API** anger du hela HTTPS-adressen för Chat Completions. Lägg aldrig nycklar i adressen.
3. Välj **Hämta modeller** eller skriv modellens ID och tryck på **Använd**. En lista kan innehålla modeller som inte stöder chatt. Ett eget API kan sakna funktionen för att hämta modeller.
4. Välj **Kod** för hjälp med Norrs JavaScript-funktioner eller **Fråga** för allmänna frågor. Skriv `/` för genvägar. Med gemet kan du bifoga en kopia av markerad kod, hela skriptet eller konsolloggen. Klicka på bilagan för att granska innehållet. **Enter** skickar, **Skift + Enter** ger en ny rad.
5. Granska svaret och välj **Infoga** för att lägga till ett kodblock eller **Ersätt markering** för att skriva över den markerade koden. Du väljer själv när skriptet körs.

**Plus** startar en ny chatt. Med klockan kan du söka i historiken, byta namn på en chatt eller radera den. En följdfråga skickar trådens tidigare meddelanden med bilagor till vald anslutning. Byter du leverantör eller adress efter ett svar startar en ny chatt. Byter du bara modell inom samma anslutning följer tråden med. En chatt rymmer högst 30 frågepar och varje anrop högst 128 KiB text inklusive instruktionerna.

Chattar och modellval sparas lokalt i `ai.dpapi`, krypterad för ditt Windows-konto. Välj **Spara för mitt Windows-konto** om nyckeln också ska sparas där. Annars glöms en ny nyckel när du stänger panelen eller växlar mellan privat och vanlig surfning. Andra program under samma Windows-konto kan komma åt sparade uppgifter. I inkognitoläge kan du använda sparade nycklar. Privata chattar sparas aldrig på disk och försvinner när du lämnar privat läge eller stänger redigeraren.

Skriptanrop med `ai.ask` är separata från chatten. Läs frågan och kontrollera mottagaren innan du godkänner varje anrop. Skriptet får läsa svaret. En extern tjänst kan spara uppgifterna eller ta betalt. **Stoppa** gör att Norr ignorerar svaret. En redan skickad fråga kan fortfarande behandlas.

### Installera lokala modeller

1. Öppna **Webbskript → AI-chatt → Installera lokal modell**. Om du har en pågående chatt når du samma vy med nedladdningspilen. Välj **Ollama** eller **LM Studio**.
2. Norr kontrollerar den lokala servern. Om den saknas öppnar knappen **Hämta** programmets officiella nedladdningssida i en bakgrundsflik. Spara eventuell osparad kod innan du byter flik. Hämta och kör Windows-installationen själv.
   - Starta [Ollama för Windows](https://ollama.com/download/windows) och låt det köras i bakgrunden. Norr använder normalt port 11434.
   - I [LM Studio](https://lmstudio.ai/download) behöver du [version 0.4.0 eller senare](https://lmstudio.ai/docs/developer/rest) för hämtningar. Gå till [Developer och aktivera Start server](https://lmstudio.ai/docs/developer/core/server). Standardporten är 1234. Om din server kräver en token, ange den i leverantörens inställningar.
3. Gå tillbaka till panelen och välj **Kontrollera igen**. Välj **Installera** vid modellen du vill använda. [Qwen 2.5 Coder 1.5B](https://ollama.com/library/qwen2.5-coder:1.5b) är ett litet alternativ för kodhjälp i Ollama. Med **Ange ett annat modell-ID** kan du också skriva exempelvis `qwen3:4b` för Ollama eller `qwen/qwen3-4b` för LM Studio.
4. Granska modellens namn och serveradressen. Storlekarna är ungefärliga nedladdningsstorlekar. LM Studio väljer variant och storlekarna där är exempel för Q4_K_M. Kontrollera ledigt diskutrymme innan du väljer **Hämta och installera**. Modellen hämtas via internet och sparas av det lokala programmet även om Norr är i inkognitoläge.
5. Du kan fortsätta surfa i samma fönster. Öppna nedladdningspilen igen för att se förloppet. När modellen syns under **Tillgängliga modeller**, klicka på **Använd**. Om LM Studio inte visar modellen, ladda den i LM Studio eller aktivera [Just in Time Model Loading](https://lmstudio.ai/docs/developer/openai-compat/models) och uppdatera listan.

Norr skickar modell-ID till den valda servern på din dator. [Ollama](https://docs.ollama.com/api/pull) visar framsteg per del av modellen. **Avbryt** stoppar Norrs anrop vid nästa svar eller tidsgräns. Kontrollera i Ollama om du vill verifiera att hämtningen har stannat. För [LM Studio](https://lmstudio.ai/docs/developer/rest/download) avslutar **Sluta följa** bara [statuskontrollen](https://lmstudio.ai/docs/developer/rest/download-status). Stoppa hämtningen i LM Studio. Inga modellfiler ingår i Norr. Hantera installerade filer i respektive program.

### Visuella steg

1. Öppna webbplatsen, tryck **Ctrl + Skift + K** och välj **Bibliotek**. Välj **Nytt stegskript** eller en mall som **Klicka på knapp**.
2. Tryck **Välj** och peka ut knappen på sidan. Norr söker först efter ett unikt ID, sedan test-ID och namn. Om det behövs skapar Norr en CSS-väljare. Esc avbryter valet. Du kan också fylla i målet själv.
3. Välj **Testa mål** för att markera träffen utan att klicka. Om flera synliga element matchar stannar skriptet. Välj då ett mer specifikt mål.
4. Använd **Kör** för att utföra stegen nu och **Spara** för att behålla skriptet i biblioteket.

| Sök med | Exempel | Vad Norr letar efter |
|---|---|---|
| ID | `visa-mer` eller `#visa-mer` | Elementets ID. Siffror och skiljetecken går bra. |
| Knapptext | `Visa fler` | Hela knapptexten. Skillnader i stora och små bokstäver och extra blanksteg ignoreras. |
| Etikett | `Din ort` | En kopplad etikett eller ett namn angivet med ARIA. |
| Namn | `city` | Attributet `name`. |
| Platshållare | `Sök efter stad` | Attributet `placeholder`. |
| Test-ID | `menu-toggle` | Attributet `data-testid`. |
| CSS | `main > h1` | En enkel CSS-väljare. Äldre skript fortsätter använda CSS. |

Med **Lägg till steg** kan du exempelvis ge ett sökfält fokus, fylla i text, välja ett alternativ i en rullista och markera nästa knapp. Du kan också dölja, rulla, vänta och pausa. Duplicera ett steg med kopieringsknappen eller ändra ordningen med pilarna. Avsluta med **Ge fokus** om du vill fortsätta skriva själv när du kör ett sparat skript från biblioteket.

För klick, textinmatning, fokus, val i rullistor och väntesteg väntar Norr normalt i högst fem sekunder. Öppna tidsinställningen i steget för att ändra tiden eller hoppa över steget om målet saknas. Ett valfritt steg stannar fortfarande vid en osäker eller tvetydig träff. Rullistor behöver vara vanliga HTML-element av typen `select` med ett val. Skript når bara huvudsidan i fliken.

Skripten körs manuellt i den aktiva fliken och gäller bara den sparade webbplatsens protokoll, värd och port. Upp till 30 steg kan köras under högst 30 sekunder. Norr kör fasta åtgärder och spärrar bland annat lösenordsfält, länkklick och skicka-knappar. En webbplats kan ändå reagera på klick och inmatning. Kör bara steg du förstår. **Skripten sparas som klartext i `scripts.json`. Lägg aldrig in lösenord, koder eller andra hemligheter.**

## Videoannonser på YouTube

Från version 0.1.2 är videofiltret på när skölden är aktiv på YouTube. Klicka på skölden på en YouTube-sida för att se status. Om du växlar skyddet laddas den aktuella fliken om. Läs in andra öppna YouTube-flikar igen för att tillämpa ändringen där.

I version 0.2.1 följer Norr spelarbyten via navigerings- och mediehändelser. Videofiltret behöver därför inte längre bevaka alla ändringar i YouTubes flöde. Nätverksfiltret är också optimerat när du kör Norr direkt med `cargo run`.

Norr tar bort kända annonsplaceringar ur spelarens data innan uppspelningen börjar och när du går vidare till en annan video. För annonser som ändå visas försöker Norr klicka på **Hoppa över** när knappen blir tillgänglig. Det här ändrar varken uppspelningshastigheten, ljudet eller positionen i videon. Sköldens räknare visar blockerade nätverksanrop och kan därför visa noll även när videofiltret har tagit bort en annonsplacering.

Filtret gäller när YouTube är huvudsidan i fliken. Inbäddade spelare på andra webbplatser, nya annonsformat och annonser som ingår i själva videoströmmen kan fortfarande visas. Sponsrade inslag som skaparen har klippt in i videon lämnas kvar.

## Godkänn cookies automatiskt

Öppna **Inställningar → Annonser och cookies** och slå på **Godkänn alla cookies automatiskt**. Reglaget blir lila när funktionen är på. Valet sparas mellan starter och är avstängt från början, även när du uppgraderar.

När du slår på funktionen försöker Norr klicka på knappen för att godkänna alla cookies i den aktiva fliken. Det kan ge webbplatsen tillåtelse att använda cookies för statistik och marknadsföring. Annonsblockeringen har en egen inställning och påverkas inte.

Norr känner igen vanliga svenska och engelska knappar, även **Accept** i GitHubs cookiefråga. Norr söker efter fördröjda meddelanden i upp till 15 sekunder, även om sidan ändrar adress utan att laddas om.

Vissa webbplatser kräver ett manuellt val, bland annat när frågan visas i en separat inbäddad ram. Slå av reglaget för att avbryta väntande försök och stänga av funktionen. Tidigare samtycken ändrar du på respektive webbplats.

## Kortkommandon

| Tangenter | Funktion |
| --- | --- |
| Ctrl + L eller F6 | Markera adressfältet |
| Ctrl + T | Öppna ny flik |
| Ctrl + Skift + N | Öppna en ny inkognitoflik |
| Ctrl + H | Visa och sök i historiken |
| Ctrl + W eller mittklick på fliken | Stäng fliken |
| Ctrl + Skift + T | Öppna den senast stängda adressen på nytt |
| Ctrl + Tab / Ctrl + Skift + Tab | Nästa / föregående flik |
| Ctrl + 1 till 8 / Ctrl + 9 | Gå till flik 1–8 / sista fliken |
| Alt + ← / Alt + → | Bakåt / framåt |
| Alt + Home | Startsida |
| Ctrl + R eller F5 | Läs in igen |
| Ctrl + D | Spara eller redigera ett bokmärke |
| Ctrl + Skift + B / Ctrl + Skift + O | Visa eller dölj bokmärkesfältet / öppna bokmärken |
| Alt + Skift + B | Fäll ihop eller ut sidofältet när **Lodräta flikar** är aktiverat |
| Ctrl + N | Öppna ett nytt fönster |
| Ctrl + F / Ctrl + P | Sök på sidan / skriv ut |
| F11 | Helskärm |
| Ctrl + , | Inställningar |
| Ctrl + Skift + Delete | Rensa webbläsardata |
| Ctrl + Skift + P | Öppna lösenordsvalvet |
| Ctrl + Skift + K | Öppna webbskript |
| Ctrl + Skift + A | Öppna AI-assistenten om den är aktiverad |
| F12 eller Ctrl + Skift + I | Öppna eller stäng panelen Granska |
| Ctrl + Skift + S | Visa annons- och spårningsskyddet |
| Ctrl + J | Hämtade filer |
| Alt + P | Öppna eller stäng bild-i-bild |
| Ctrl + U | Visa sidans källkod i en ny flik |
| Ctrl + plus / minus / 0 | Öka, minska eller återställ zoom |
| Alt + F | Öppna menyn |

## Profil och begränsningar

Norr sparar inställningar, bokmärken med mappar, historik, hämtningar och flikar i `%LOCALAPPDATA%\Norr\norr.sqlite3`. Historikens adresser och sidtitlar, filer i hämtningslistan och sessionsuppgifter skyddas med Windows DPAPI. Inställningar, bokmärken och tidsstämplar kan läsas av den som har tillgång till profilmappen. Lösenord och API-nycklar finns kvar i separata Windows-skyddade valv. Stäng alla Norr-fönster innan du säkerhetskopierar hela profilen. Ta med eventuella `-wal`- och `-shm`-filer.

**När du uppgraderar från 0.8.0** uppdaterar Norr den befintliga SQLite-databasen och sätter `vertical_tabs` till `false` en gång. Om du sedan aktiverar **Lodräta flikar** behåller Norr ditt val vid nästa start. Använd samma version i alla fönster som delar profil.

**När du uppgraderar från en version före 0.8.0** importerar Norr `settings.json`, `history.dpapi`, `session.dpapi` och `downloads.dpapi` tillsammans. Om en fil är skadad eller inte kan låsas upp avbryts importen utan att skriva över den. Originalen finns kvar efter importen. Vid radering av historik, hämtningar eller sessionsdata tar Norr också bort den äldre kopian för den berörda listan.

WebView2 sparar bland annat kakor och webbplatsdata i undermappen `WebView2`. Din vanliga Edge-profil används inte. Ange miljövariabeln `NORR_PROFILE` före start för att välja en separat profilmapp.

Norr använder [ikonen från WebView2](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2_15) utan att skicka adresser till en extern ikontjänst. I profilens `favicons.json` sparas ikoner för upp till 256 bokmärkta webbplatser. Bokmärken med samma protokoll, värdnamn och port delar ikon. När du tar bort det sista bokmärket för en webbplats tar Norr även bort ikonen ur den filen.

Norr saknar bland annat synkronisering, tillägg och automatisk uppdatering av själva programmet. Popupfönster som du själv öppnar visas som flikar och behåller kontakten med sidan, vilket många inloggningar kräver. Filtren kan missa annonser, särskilt videoannonser som levereras tillsammans med innehållet. Siffran vid skölden räknar blockerade anrop. Den inkluderar inte element som döljs med CSS.

Norr, flikarna och WebView2 delar en webbläsarmiljö. Minnesbehovet varierar med antal flikar, innehåll, bildskärm och grafikdrivrutin. Ett viloläge minskar arbetet för en bakgrundsflik men frigör inte allt dess minne.

## Mät farten

I version 0.7.4 kan Norr skicka en vanlig HTTP- eller HTTPS-länk till ett redan öppet fönster utan att läsa in inställningarna igen. I ett nytt fönster får webbmotorn börja starta medan Norr kontrollerar bokmärkena. Bokmärkesfältet räknar bara fram så många poster som får plats. Resten hämtas när du öppnar menyn med fler bokmärken.

I version 0.7.3 är de inbyggda filterlistorna komprimerade. Norr packar upp dem i minnet när de behövs, till exempel vid första starten eller om en hämtad lista har skadats. Det ger en mindre programfil. Ett fönster som använder de inbyggda listorna behöver då cirka 6,4 MiB för en egen kopia. Fönster som använder en giltig hämtad lista kan fortsätta dela den i minnet.

När många rader på en sida byts ut samtidigt samlar Norr ihop ändringarna och letar efter annonsnamn i korta pass. Norr undviker också att uppdatera fönstertiteln och sidans storlek när de är oförändrade.

I version 0.7.2 startar webbmotorn innan Norr läser historiken och bokmärkesikonerna. När du öppnar en länk samtidigt som du återställer en session väntar de gamla flikarna tills du väljer dem. Vanliga webbsidor kan börja laddas medan videofiltret förbereds. En omdirigering till en videosida väntar på filtret.

På stora sidor går annonsfiltret igenom sidans element i korta pass. Norr återanvänder stilmallen om webbsidan redan har fått den. Flera fönster kan dela samma skrivskyddade filterfil i minnet när filsystemet tillåter det. Annars läser varje fönster in en egen kopia.

I version 0.7.1 startar Norr webbläsarmotorn medan verktygsfältet förbereds. Under sidladdning samlar Norr ihop uppdateringar av flikarna och skölden så att fler nätverksanrop kan hanteras mellan omritningarna. Adressfältet jämför historik och bokmärken i ett gemensamt uppslag och kopierar bara de sju bästa förslagen.

I 0.7.6 laddas den verifierade kärnan parallellt med att Norr skapar sitt eget fönster och förbereder WebView2. Vid vanlig start kan första fliken börja skapas tidigare. Adressen skickas till motorn först när kärnan har valt profil och anslutit skydden. Annonsfiltret läser stora dokument i grupper om högst 128 element mellan kontrollerna av tidsbudgeten.

Sedan 0.7.5 startar ett litet program som skickar godkända webblänkar vidare till ett befintligt fönster eller verifierar och laddar webbläsarkärnan. Flikar som är färdigladdade, dolda och får vila kan använda mindre minne. Vi återanvänder symbolernas textlayout och minskar arbetet för stora samlingar av flikar och bokmärken.

Mappen `bench` innehåller lokala testsidor. När filterlistorna har hämtats i standardprofilen kan du stänga Norr och köra `bench\2-Efter.cmd` för att mäta programmet i `target\release`. Kör sedan `bench\Make-Report.ps1` för att skapa `bench\results\report.html`. Behåll mätdata lokalt eftersom de kan innehålla sökvägar och uppgifter om datorn.

## Bygg från källkod

Kör `build.cmd` i projektroten. Bygget kräver Rust stable för `x86_64-pc-windows-msvc`, Visual Studios C++-verktyg för x64 och Windows SDK med `rc.exe`. Bygget kör enhetstesterna och skapar både **target\release\norr.exe** och **target\release\norr_core.dll**.

I en Visual Studio Developer PowerShell med Rust och Windows SDK kan du även köra

```powershell
cargo test --locked
cargo test --locked --release start_smoke -- --ignored --nocapture
cargo test --locked --release appearance_smoke -- --ignored --nocapture
cargo test --locked browser_smoke -- --ignored --nocapture
cargo test --locked browsing_smoke -- --ignored --nocapture
cargo test --locked media_smoke -- --ignored --nocapture
cargo build --locked --release
cargo build --locked --release --manifest-path launcher\Cargo.toml --target-dir target
cargo test --locked --release --manifest-path launcher\Cargo.toml --target-dir target
```

Det separata integrationstestet kör Norr utanför skärmen med en tillfällig profil under `target`. Det kontrollerar sökfält, verkliga förfrågningar till en lokal HTTP-server, CSS, webbplatsundantag, historik, bokmärken och vila. Testet simulerar att 30 sekunder har gått för bakgrundsfliken. Det testar även automatiskt samtycke, fördröjda cookiefrågor och avstängning med lokala testsidor. En lokal spelarsida testar annonsfält, förhandsladdning, knappen för att hoppa över annonser och sköldens av- och påläge. Ingen video hämtas under testet.

En separat lokal inloggningssida provar lösenordsgenerering, lagring och manuell ifyllning med testuppgifter. Testet provar också menyn, bokmärkesmappar och skriptredigeraren. Det kontrollerar att en webbplatsikon visas på fliken och i bokmärkena och att den kan läsas in igen från profilen. Lokala testkontroller verifierar elementval, förhandsvisning, klick med ID och knapptext, en fördröjd knapp, formulärfält, rullistor och hantering av flera träffar. Ingen Windows Hello-dialog öppnas i testet.

AI-delen av `browser_smoke` använder lokala testservrar för Ollama och LM Studio. Testet kontrollerar att modellhämtning kräver bekräftelse, att listan uppdateras efter hämtning och att användaren kan välja den nya modellen. Det kontrollerar även skriptfrågor, följdfrågor i chatten, kodinfogning, ångra, bilagor, modellsökning, sparade chattar och assistentens stegförslag. Inga modellfiler, nycklar eller molnkonton behövs.

Kör `node --test tests/assistant*.test.js` från projektroten med en aktuell Node.js-version för att testa sidutdrag, inspelning och hanteringen av modellsvar utan att starta webbläsaren.

Testet `media_smoke` visar kort ett riktigt bild-i-bild-fönster med en lokal, ljudlös testvideo. Det provar även inbäddad video på en annan domän, flikvila, källkodsvyn och spelarens egen enhetslista. En lokal testsida med YouTube-adress och en simulerad Chromecast kontrollerar att enhetslistan visas och att video-id, paus och stopp fungerar. Testerna ansluter aldrig till en riktig tv.

Testet `browsing_smoke` använder en tillfällig profil för att kontrollera cookies, lokal lagring, inkognitoflikar, automatisk växling via adresser och omdirigeringar samt sökning och rensning av historik. Det kontrollerar att den låsta domänlistan avvisar ändringar och simulerar en godkänd upplåsning utan Windows Hello-dialog.

## Filter och beroenden

EasyList och EasyPrivacy är inbyggda. Norr hämtar dessutom nya versioner var fjärde dag, tillsammans med uBlocks filter och Frellwits svenska filter. Listorna kommer från deras egna webbplatser, byggs om på datorn och sparas i profilens mapp `filters`. Om något går fel används de tidigare listorna. Under **Inställningar → Annonsblockering** kan du uppdatera direkt, välja listor eller stänga av hämtningen. Norr skickar inga uppgifter om vilka sidor du besöker.

Norr lägger in webbplatsens regler och döljer vanliga annonsrutor tidigt. När generella regler är tillåtna söker Norr även efter fler klassnamn och id:n i korta pass när sidan har tid över. Medan bevakningen är igång kontrolleras bara nya eller ändrade element. När du rullar efter en längre paus söker Norr igenom sidan igen för att fånga upp ändringar från pausen.

Videofiltret ligger separat i `assets/youtube-data.js` och `assets/youtube-player.js`. För exempel på vilka fält som används för annonsplaceringar, se [Braves filter](https://github.com/brave/adblock-lists/blob/master/brave-lists/brave-ios-specific.txt) och [uBlock Origins filter](https://github.com/uBlockOrigin/uAssets/blob/master/filters/quick-fixes.txt). För att uppdatera EasyList och EasyPrivacy i källprojektet, kör följande kommandon och granska de nya listorna före ombyggnad.

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File .\scripts\update-filters.ps1
.\build.cmd
```

Använd därefter de två nya programfilerna och licensfilerna i `target\release`. Se [Norrs villkor](../LICENSE), [filter och licenser](../filters/NOTICE.md) och [övriga beroenden](../THIRD-PARTY.txt).

För att köra Norr behövs [WebView2 Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download) och [Visual C++ Runtime för x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist).
