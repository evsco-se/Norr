# Filter och licenser i Norr

## EasyList och EasyPrivacy

[The EasyList authors](https://easylist.to/) har skapat [EasyList](https://easylist.to/easylist/easylist.txt)
och [EasyPrivacy](https://easylist.to/easylist/easyprivacy.txt). Versionsnummer,
datum och källkodsversion står överst i respektive fil i källpaketets
`filters`-katalog. Filerna är oförändrade kopior. Vid bygget kompileras
reglerna som stöds till ett gemensamt binärt filterindex i programmet.

Listorna och det sammanställda indexet distribueras enligt
[CC BY-SA 3.0 Unported](https://creativecommons.org/licenses/by-sa/3.0/)
([licenstext](CC-BY-SA-3.0.txt)). Se även [EasyLists licensinformation](https://easylist.to/pages/licence.html).

## adblock-rust

Norr använder [Braves adblock-rust](https://github.com/brave/adblock-rust)
utan ändringar. [Källkoden för version 0.14.0](https://static.crates.io/crates/adblock/adblock-0.14.0.crate)
distribueras enligt [Mozilla Public License 2.0](MPL-2.0.txt).

## Uppdatera listorna från källprojektet

Kör `powershell -NoProfile -ExecutionPolicy RemoteSigned -File .\scripts\update-filters.ps1` i projektmappen.
Granska ändringarna och kör `.\build.cmd` för att testa och bygga om både kärnan och startprogrammet.
De inbyggda listorna används tills Norr har hämtat nyare.

## Listor som hämtas när Norr körs

Norr bygger ett filterindex på datorn och kan hämta nya versioner av EasyList och EasyPrivacy från [easylist.to](https://easylist.to/).
Följande extra listor hämtas separat och ingår inte i programmet eller källpaketet.

- [uBlock filters](https://github.com/uBlockOrigin/uAssets) (filters, privacy och unbreak), [GPLv3](https://github.com/uBlockOrigin/uAssets/blob/master/LICENSE).
- [Frellwits svenska filter](https://github.com/lassekongo83/Frellwits-filter-lists), [GPLv3](https://github.com/lassekongo83/Frellwits-filter-lists/blob/master/LICENSE).

Regler som kräver uBlock Origins egna skript eller ersättningsfiler hoppas över.

Norr kontrollerar nätverksanrop och döljer element med hjälp av
webbplatsspecifika CSS-regler och de generella regler som passar sidans klassnamn.
Programmet kör inga skript från listorna.
