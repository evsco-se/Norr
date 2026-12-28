# Säkerhet i Norr

## Rapportera ett problem

Kontakta projektets ansvariga privat. Ange Norr-version, WebView2-version och hur felet kan återskapas med testdata. Versionsnumren finns under **Om Norr**. Undvik att bifoga verkliga konton, profiler, skärmbilder med privata flikar eller nätverksloggar.

## Lokala uppgifter

- Låt profilen ligga i `%LOCALAPPDATA%\Norr` eller välj en annan mapp utanför Git med `NORR_PROFILE`.
- Sparade AI-nycklar och chattar finns i `ai.dpapi`. Håll hela profilen privat, även krypterade filer, bokmärken, sparade skript och WebView2-data.
- Skriv aldrig nycklar i källkod, webbadresser, testdata, Git-meddelanden eller dokumentation. Granska bilagor innan du delar en chatt eller felrapport.
- Använd separata testprofiler. `target/` kan innehålla skärmbilder, cookies och testdata. `bench/results/` kan innehålla lokala sökvägar.

## Före överföring

Kontrollera att mottagaren har behörighet och att Git-projektet är privat. Granska filerna, ändringarna och den identitet som ska stå i Git-historiken.

```powershell
git status --short
git diff --cached --stat
git diff --cached
git var GIT_AUTHOR_IDENT
powershell -NoProfile -ExecutionPolicy RemoteSigned -File .\scripts\check-transfer.ps1
```

Kontrollskriptet kräver Git och [Gitleaks](https://github.com/gitleaks/gitleaks) i `PATH`. Det körs lokalt i en fullständig klon. Det kontrollerar spårade filer mot `.gitignore` och söker efter hemligheter i förberedda ändringar och historiken för alla lokala Git-referenser. Kör det på nytt efter sista committen. Kontrollen skickar ingenting och ersätter inte en manuell granskning av exempelvis bilder, filnamn och metadata.

`.gitleaks.toml` gör ett avgränsat undantag för Git-referenser i EasyLists ursprungliga kommentarer. När du uppdaterar filter eller beroenden, kontrollera även källor och villkor i `filters/NOTICE.md` och `THIRD-PARTY.txt`.

## Om en hemlighet har lagts till

Stoppa överföringen. Ta bort uppgiften från ändringarna och kontrollera om den finns i tidigare committer. Om nyckeln har delats eller kan ha exponerats, spärra den hos leverantören och skapa en ny. Samordna eventuell rensning av delad historik med projektets ansvariga. Att lägga till ett filnamn i `.gitignore` tar inte bort tidigare kopior ur Git.
