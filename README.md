# Hockey Stats

Ett terminalprogram i Rust (baserat på `shl_stats`) som visar matchresultat, spelarstatistik, serietabell, målvaktsstatistik och live-matcher från [stats.swehockey.se](https://stats.swehockey.se/).

Vid start får du välja vilken serie du vill se statistik från:

1. **SHL** (förvald)
2. **HockeyAllsvenskan**
3. **SDHL**

## Krav

- Rust och Cargo, installerade via [rustup](https://rustup.rs/).
- En terminal som stöder tangentbordsinmatning och färger.
- Internetanslutning vid körning. Cargo hämtar också projektets beroenden vid första bygget.

## Installera och bygg

Bygg och kör från projektmappen:

```sh
cargo run
```

Eller installera binären lokalt i `~/.cargo/bin`:

```sh
cargo install --path .
hockey_stats
```

## Välja serie

När programmet startar visas en valmeny med **SHL** markerat som standard, följt av **HockeyAllsvenskan** och **SDHL**.

| Tangent | Funktion |
| --- | --- |
| `↑` / `↓` eller `k` / `j` | Flytta markeringen |
| `Enter` | Öppna vald serie |
| `1`, `2`, `3` | Välj och öppna SHL, HockeyAllsvenskan eller SDHL direkt |
| `q` eller `Esc` | Avsluta |

Inne i statistikvyn kan du när som helst trycka `Backspace` för att gå tillbaka och byta serie.

## Flikar och navigering

Tryck `Tab` eller `→` för nästa flik och `←` för föregående. Flikarna är Matcher, Spelare, serietabell (`SHL-TABELL` / `HA-TABELL` / `SDHL-TABELL`), Målvakter och Live. Använd `↑`/`↓` eller `k`/`j` för att flytta markeringen i listan.

Tryck `PageUp` för en äldre säsong och `PageDown` för en nyare (`[` och `]` fungerar också). Tryck `r` för att hämta om statistiken för vald säsong. Tryck `Backspace` för att byta serie, och `q` eller `Esc` för att avsluta när du inte skriver i ett sökfält.

## Matcher

Visar matcherna från hela säsongen med start vid senaste spelade / kommande matcher.

| Tangent | Funktion |
| --- | --- |
| `f` | Filtrera matcher på lag. Skriv in lagnamn och tryck `Enter`. `Esc` rensar lagfiltret. |

## Spelare

Visar spelare från alla lag i vald serie med GP, mål, assist, poäng, +/-, utvisningsminuter (PIM), samt mål-, assist- och poängsnitt per match.

| Tangent | Funktion |
| --- | --- |
| `/` | Sök efter spelarnamn. Skriv söktext och tryck `Enter`. `Esc` rensar sökningen. |
| `l` | Filtrera på lag. Skriv hela eller en del av lagnamnet och tryck `Enter`. `Esc` rensar lagfiltret. |
| `g`, `a`, `p`, `x` | Sortera globalt på mål, assist, poäng eller +/-. |
| `i` | Sortera globalt på utvisningsminuter (PIM). |
| `m`, `b`, `e` | Sortera globalt på mål-, assist- eller poängsnitt per match. |
| Versalerna `G`, `A`, `P`, `X`, `I`, `M`, `B`, `E` | Sortera först alfabetiskt per lag och sedan på motsvarande statistik, inklusive PIM med `I`. |

Tryck samma sorteringstangent igen för att vända sorteringsordningen. Den aktiva sorteringskolumnen markeras i fetstil. Sökning och lagfilter kan användas tillsammans.

## Tabell

Visar spelade matcher, vinster, oavgjorda, förluster, gjorda och insläppta mål, målskillnad, poäng och poäng per match.

| Tangent | Funktion |
| --- | --- |
| `p` | Sortera på totalpoäng. |
| `s` | Sortera på poäng per match. |

Tryck samma tangent igen för att vända sorteringsordningen.

## Målvakter

Visar spelade matcher (GP), skott emot, räddningsprocent, vinster och räddade skott.

| Tangent | Funktion |
| --- | --- |
| `g` | Sortera på spelade matcher. |
| `s` | Sortera på skott emot. |
| `v` | Sortera på räddningsprocent. |
| `w` | Sortera på vinster. |
| `c` | Sortera på räddade skott. |
| Versalerna `G`, `S`, `V`, `W`, `C` | Sortera först alfabetiskt per lag och sedan på statistiken. |

Tryck samma tangent igen för att vända sorteringsordningen. Den aktiva sorteringskolumnen markeras i fetstil.

## Live

Visar ställning och period/tid för matcher i vald serie som spelas just nu. Vyn uppdateras automatiskt var 30:e sekund när Live-fliken är öppen. Tryck `r` för att hämta senaste läget direkt.

## Datakälla

Statistiken hämtas från Svenska Ishockeyförbundets webbplats stats.swehockey.se. Programmet läser sajtens HTML, så ändringar i sidornas struktur kan kräva uppdateringar av parsern.
