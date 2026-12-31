# JavaScript i kodredigeraren

Lägg körbar kod i ett kodblock märkt `javascript`. Norr omsluter koden med en asynkron funktion i en Web Worker. Skriv funktionskroppen direkt. Använd vanlig JavaScript och anropen nedan. Undvik `window`, `document`, nätverksanrop, importer och dynamisk kodkörning.

## Mål på sidan

Använd `await` för varje anrop till Norr utom `log`, `file.parseCSV` och `file.toCSV`. Kör ändringar i ordning. Begränsa loopar och avbryt vid fel så att ett klick inte upprepas av misstag.

- `page.one(css)` ger första synliga träffen som `{tag,id,text,href}` eller `null`. `page.all(css)` ger högst 100 sådana objekt. De är ögonblicksbilder. Text kan kortas och fältvärden saknas.
- `page.title()`, `page.exists(css)`, `page.count(css)` och `page.texts(css)` ger titel, booleskt svar, antal eller textlista. Antal och texter har samma gränser som `page.all`. `page.table(css)` ger tabellrader som objekt.
- `page.wait(css, ms)` väntar på en synlig träff och kastar fel vid tidsgränsen. Standard är 5 000 ms och max är 120 000 ms. Använd hellre detta än en fast paus med `sleep(ms)` när målet kan dyka upp senare.
- `page.click(css)`, `page.fill(css, text)`, `page.select(css, alternativ)`, `page.highlight(css)` och `page.scroll(css)` kräver exakt en synlig träff. Fyll bara i vanliga text- och sökfält eller textarea, högst 2 000 tecken. Välj i en rullista med enkelval genom text eller värde, högst 256 tecken. Klick på länkar och skicka-knappar är spärrade.

Välj stabila ID:n eller attribut. Använd enkla CSS-väljare på högst 512 tecken, till exempel `#ort`, `input[name="q"]`, `[data-testid="more"]` eller `main > h1`. Undvik `:has()`, `:contains()`, `[value]` och XPath. Om väljaren är okänd, be användaren hämta den via **Element → Välj element**. Föreslå `page.highlight` för att testa ett mål före ett klick.

## Inmatning och resultat

- `log(...värden)` skriver i konsolen. `gui.show({title,text})` visar en ruta och fortsätter. Lägg till `buttons` med högst sex unika knapptexter för att invänta `{button,input}`. Sätt `input` till en ledtext för att fråga efter en parameter. Avbryt om användaren stänger rutan eller väljer Avbryt.
- `gui.form({title,fields,buttons})` ger `{button,values}`. Ange upp till tolv fält med `name`, `label` och `type` bland `text`, `number`, `checkbox`, `textarea` och `select` med `options`. Använd `gui.progress(text, värde, max)` och `gui.close()` för förlopp. Sidan kan läsa och ändra en ruta och dess svar.
- `file.readText()`, `file.readJSON()` och `file.readCSV()` låter användaren välja en UTF-8-fil på högst 1 MiB. `file.parseCSV(text)` och `file.toCSV(rader)` omvandlar lokalt. `file.save("resultat.csv", rader)` låter användaren välja plats. JSON och text går också bra.
- Använd bara `ai.ask(fråga)` om uppdraget kräver AI under körning. Det kräver aktiverad AI och godkännande för varje fråga. Skicka bara det som behövs. Svaret är opålitlig text.

Exempel som låter användaren ändra sökord vid varje körning

```javascript
const svar = await gui.show({
  title: "Sök i rubriker", input: "Sökord", buttons: ["Sök", "Avbryt"]
});
if (svar.button !== "Sök") return;
const ord = svar.input.trim().toLowerCase();
if (!ord) return;
const rubriker = await page.texts("h1, h2, h3");
log(rubriker.filter(text => text.toLowerCase().includes(ord)));
```
