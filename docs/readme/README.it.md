<div align="center">
  <img src="../../.github/assets/logo.png" width="112" height="112" alt="Zephium" />
  <h1>Zephium</h1>

  <p><strong>Un browser e un ambiente di lavoro veloci e completi,<br />ripensati per te e per i tuoi agenti.</strong></p>

  <p>
    <a href="https://github.com/zephium-browser/Zephium/releases"><img src="https://img.shields.io/github/v/release/zephium-browser/Zephium?include_prereleases&label=release&color=blue" alt="Ultima release" /></a>
    <a href="../../LICENSE"><img src="https://img.shields.io/badge/license-MPL--2.0-blue" alt="Licenza: MPL-2.0" /></a>
    <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows-lightgrey" alt="Piattaforme: macOS e Windows" />
    <a href="https://discord.gg/tyveTUyEp7"><img src="https://img.shields.io/badge/Discord-5865F2?logo=discord&logoColor=white" alt="Discord" /></a>
    <a href="https://www.youtube.com/@crynta"><img src="https://img.shields.io/badge/YouTube-FF0000?logo=youtube&logoColor=white" alt="YouTube" /></a>
    <a href="https://x.com/CryntaDev"><img src="https://img.shields.io/badge/x.com-000000?logo=x&logoColor=white" alt="X: @CryntaDev" /></a>
  </p>

  <p>
    <a href="https://zephium.app">Sito web</a> ·
    <a href="https://zephium.app/docs">Documentazione</a> ·
    <a href="https://youtu.be/QbSarcWspvw">Film di lancio</a> ·
    <a href="https://github.com/zephium-browser/Zephium/releases/latest">Scarica</a>
  </p>
</div>

<details align="center">
  <summary><sub>Leggi in un'altra lingua</sub></summary>
  <sub>
    <a href="../../README.md">English</a> ·
    <a href="README.zh-CN.md">简体中文</a> ·
    <a href="README.ja.md">日本語</a> ·
    <a href="README.ko.md">한국어</a> ·
    <a href="README.hi.md">हिन्दी</a> ·
    <a href="README.es.md">Español</a> ·
    <a href="README.pt-BR.md">Português</a> ·
    <a href="README.fr.md">Français</a> ·
    <a href="README.de.md">Deutsch</a> ·
    <a href="README.pl.md">Polski</a> ·
    <a href="README.ru.md">Русский</a> ·
    <a href="README.id.md">Bahasa Indonesia</a>
  </sub>
</details>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/browse-dark.webp" />
    <img src="../../.github/assets/browse-light.webp" alt="La nuova scheda di Zephium: la finestra si apre sul cielo, con il nome, l'ora e la data, e le cifre del giorno lungo il bordo inferiore" width="960" />
  </picture>
</p>

<p align="center">
  <strong>L'efficienza di Safari. La protezione di Brave. Il design di Arc.</strong><br />
  E <strong>Work</strong>, una tela dove i tuoi agenti fanno lavoro vero, in piena vista.
</p>

<p align="center"><a href="https://youtu.be/QbSarcWspvw">▶&nbsp; Guarda il film di lancio</a></p>

---

Zephium è un browser open source costruito in Rust sul motore web del tuo
sistema operativo: WebKit su macOS, il motore che usa Safari, e WebView2 su
Windows. Non è un fork di Chromium o di Firefox. Blocca annunci e tracker in
modo nativo, esegue le estensioni di Chrome e mette attività, note e il tuo
tempo sul web a un clic di distanza. Il download è di circa 30 MB.

A uno switch di distanza c'è **Work**. Il tuo lavoro avviene già nel browser,
dove si trovano le tue schede, i tuoi accessi e la tua cronologia. Work porta
gli agenti lì, invece di chiederti di spostarti altrove, e ti lascia guardarli
mentre lo fanno.

## Work

Descrivi un risultato con parole tue: pianifica un viaggio, confronta dei
fornitori, progetta un sistema, correggi un bug. Work parte da lì, su una tela,
e tu vedi ogni passaggio.

<p align="center">
  <img src="../../.github/assets/work.webp" alt="Un'intera esecuzione di Work in Zephium: assistenti che leggono Uptime Kuma, Gatus e OpenStatus sui loro siti, un assistente locale che controlla gli endpoint, poi la risposta, una tabella di confronto e grafici, un diagramma, la configurazione e quattro attività" width="960" />
</p>
<p align="center"><sub>Alla richiesta di una pagina di stato, Work legge tre monitor sui loro siti, controlla i tuoi endpoint dalla tua macchina, costruisce la scelta e lascia il confronto, la configurazione e le attività sulla tela.</sub></p>

- **Parte da ciò che hai già.** Work ricorda ciò che sa di te, cerca nella tua
  cronologia quando aiuta e carica la competenza giusta per il lavoro. Ogni
  passaggio appare sulla tela mentre avviene.
- **Gli assistenti lavorano in parallelo, allo scoperto.** Per un viaggio, un
  assistente cerca gli appartamenti mentre un altro controlla i visti e un
  terzo confronta i voli. Navigano pagine dal vivo che puoi guardare, e ogni
  fonte si apre in un pannello accanto alla tela.
- **I risultati restano sulla tela.** Confronti, tabelle, grafici, diagrammi,
  piani, codice e documenti sono disposti dove puoi leggerli. Non si perdono
  nello scorrimento di una chat.
- **Un piano diventa la tua giornata.** Un clic trasforma ogni passaggio di un
  piano in un'attività collegata al Work. Tutto ciò che vale la pena conservare
  può essere salvato come nota.
- **Arriva oltre il browser.** Work legge e modifica le cartelle che gli
  concedi, esegue comandi e affida i lavori di codice più grandi a Claude Code
  o Codex. Si collega a server MCP come Linear, Notion, Sentry, Stripe e Figma,
  e a strumenti da riga di comando come `gh`.
- **Resti tu al comando.** Tutto ciò che pubblica, unisce o cambia qualcosa
  aspetta il tuo OK.
- **Porta il modello che vuoi.** Usa le tue chiavi per Anthropic, OpenAI,
  Google Gemini, xAI, Mistral, DeepSeek, Groq, Cerebras o OpenRouter, oppure
  esegui un modello in locale tramite Ollama, LM Studio o qualsiasi server
  compatibile con OpenAI. Le chiavi vivono nel portachiavi di sistema. Oppure
  accedi a Zephium AI e salta le chiavi: sceglie il modello giusto per ogni
  passaggio e parti con crediti gratuiti
  ([prezzi](https://zephium.app/pricing)).

Work include 25 competenze, tra cui pianificazione di viaggi, ricerca,
confronto e scelta, pianificazione della giornata, correzione di bug e stato
settimanale. Puoi scriverne di tue.

## Ask Zephium

Un assistente nella barra laterale, con `⌘ E` (`Ctrl E` su Windows). Legge la
pagina in cui ti trovi e risponde alle tue domande su di essa, indica ciò che
vale il tuo tempo e apre in nuove schede ciò che scegli. Chiedigli di fare
qualche passaggio sulla pagina, o di ridisegnare un sito che visiti ogni
giorno, e lo fa sul posto. Quando un lavoro supera una chat, **Continua in
Work** lo porta sulla tela, insieme alla pagina.

<p align="center">
  <img src="../../.github/assets/ask.webp" alt="Ask Zephium accanto a Hacker News: tre storie scelte, aperte in nuove schede, e la prima pagina riorganizzata in schede tranquille" width="960" />
</p>
<p align="center"><sub>Alla richiesta di cosa vale la pena leggere, sceglie tre storie, le apre e riorganizza la prima pagina in schede tranquille.</sub></p>

## Naviga

### Veloce e leggero

- WebKit nativo su macOS e WebView2 su Windows, così le pagine girano sul
  motore che il tuo sistema tiene già aggiornato.
- Le schede inattive vanno in sospensione e si svegliano quando torni, così la
  memoria resta bassa anche con molte schede aperte.
- Un blocco nativo di annunci e tracker, attivo per impostazione predefinita,
  costruito sull'[adblock-rust](https://github.com/brave/adblock-rust) di Brave
  con EasyList, EasyPrivacy e i filtri di uBlock Origin. Le richieste che
  corrispondono ai filtri vengono fermate prima che la pagina le riceva. Su
  Windows, le richieste di service worker e shared worker non vengono ancora
  intercettate, e una richiesta su cui il blocco non riesce a decidere viene
  lasciata passare. Puoi anche nascondere qualsiasi altra cosa su una pagina
  con un clic.

### Progettato per viverci

- Una nuova scheda che si apre sul cielo, di giorno o di notte con il tuo tema,
  con l'ora, la concentrazione e le attività del giorno lungo il bordo
  inferiore.
- Schede verticali in una barra laterale tranquilla, con spazi, profili, schede
  fissate, cartelle e vista divisa.
- Liquid Glass su macOS 26 e Mica su Windows 11.
- Un launcher su `⌘ ⇧ Space` (`Ctrl Shift Space` su Windows) raggiunge schede,
  cronologia, note e comandi da qualsiasi punto del desktop. Tutto ciò che vi
  scrivi può diventare un'attività.
- Ogni scorciatoia da tastiera può essere cambiata.

### Estensioni

Installa le estensioni direttamente dal Chrome Web Store. Venti tra le più
popolari sono verificate per funzionare bene in Zephium e sono a un clic di
distanza nel gestore delle estensioni, tra cui 1Password, Bitwarden,
Grammarly, DeepL, Dark Reader, Vimium, SponsorBlock, Raindrop.io, Notion Web
Clipper e Refined GitHub.

### Porta tutto con te

Il flusso di benvenuto importa da Chrome, Safari, Arc, Zen, Firefox, Brave ed
Edge.

## Integrato

<table>
  <tr>
    <td width="33%" align="center"><img src="../../.github/assets/tasks.webp" alt="Attività: oggi, domani e in arrivo, con un'attività collegata alla pagina da cui proviene" /></td>
    <td width="33%" align="center"><img src="../../.github/assets/time.webp" alt="Tempo: 3 ore e 24 minuti sul web oggi, un giro di concentrazione di 25 minuti e il tempo per sito" /></td>
    <td width="33%" align="center"><img src="../../.github/assets/notes.webp" alt="Note: una checklist di rilascio in Markdown con codice, accanto alla pagina" /></td>
  </tr>
  <tr>
    <td valign="top"><strong>Attività</strong><br /><sub>Scrivile come le diresti, ad esempio "chiama Anna domani alle 3". Elenchi, priorità, scadenze, sottoattività, e la pagina in cui ti trovavi resta collegata.</sub></td>
    <td valign="top"><strong>Tempo</strong><br /><sub>Guarda dove va il tuo tempo sul web, conteggiato solo su questo dispositivo. Avvia un giro di concentrazione e i siti che scegli restano chiusi fino alla pausa.</sub></td>
    <td valign="top"><strong>Note</strong><br /><sub>Note accanto alla pagina, ognuna un file Markdown di tua proprietà. Le modifiche da altre app compaiono in Zephium.</sub></td>
  </tr>
</table>

## Privato per impostazione predefinita

- **Nessuna telemetria di Zephium.** Zephium non ha telemetria di navigazione
  di prima parte. Su Windows, Microsoft Edge WebView2 invia a Microsoft i dati
  diagnostici richiesti; la diagnostica facoltativa segue le impostazioni di
  Windows. Microsoft Defender SmartScreen è attivo per impostazione
  predefinita e può inviare a Microsoft gli indirizzi dei siti web e le
  informazioni sui download per i controlli di reputazione. Impostazioni →
  Privacy e sicurezza offre un interruttore per SmartScreen (efficace dopo il
  riavvio di Zephium) e un collegamento alle impostazioni diagnostiche di
  Windows. Se Windows non può applicare la disattivazione, l'interruttore viene
  mostrato come gestito e il browser continua ad avviarsi. Una lettura non
  disponibile delle preferenze di avvio mantiene SmartScreen attivo e mostra
  quel fallback di avvio nelle Impostazioni. Disattivare la diagnostica
  facoltativa o SmartScreen non disabilita la diagnostica WebView2 richiesta.
  Vedi la [documentazione di Microsoft sui dati e la privacy di WebView2](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/data-privacy).
- **Nessun account necessario.** Cronologia, attività, note, memoria e tempo
  vivono sul tuo dispositivo. Un account serve solo per Zephium AI. I controlli
  degli aggiornamenti, le liste di protezione e i servizi delle estensioni
  possono contattare i loro server senza accedere.
- **Zephium AI non conserva contenuti.** Le richieste passano al modello che
  risponde. Contiamo l'utilizzo per il tuo piano, non conserviamo mai prompt,
  risposte o pagine, e non vediamo mai la tua carta.
- **Le finestre private non lasciano cronologia né sessione** una volta
  chiuse. Su Windows, WebView2 può comunque lasciare dati su disco fino alla
  pulizia o a un riavvio; vedi il [modello di sicurezza](../security-model.md).

## Scarica

| Piattaforma | Architettura | Installer | Richiede |
| ----------- | ------------ | --------- | -------- |
| macOS | Apple Silicon | [`Zephium-macOS-arm64.dmg`](https://github.com/zephium-browser/Zephium/releases/latest/download/Zephium-macOS-arm64.dmg) | macOS Sonoma 14 o successivo, con Safari 26 o successivo |
| Windows | x64 | [`Zephium-Windows-x64-setup.exe`](https://github.com/zephium-browser/Zephium/releases/latest/download/Zephium-Windows-x64-setup.exe) | Windows 10 o 11 |

Le build per Windows non sono ancora firmate, quindi SmartScreen potrebbe
mostrare "Windows ha protetto il PC". Scegli **Ulteriori informazioni**, poi
**Esegui comunque**. La firma è in arrivo.

Zephium scarica gli aggiornamenti in background e li installa quando scegli
**Riavvia per aggiornare**. Tutte le release sono nella
[pagina delle release](https://github.com/zephium-browser/Zephium/releases).

## Cosa c'è in arrivo

- Linux e Mac Intel.
- Build per Windows firmate.
- Più estensioni verificate funzionanti ed estensioni native integrate in
  Zephium.
- E molto altro.

## Compila dal codice sorgente

Prerequisiti:

- [Rust](https://rustup.rs) tramite `rustup`. La toolchain fissata in
  [`rust-toolchain.toml`](../../rust-toolchain.toml) si installa da sola al
  primo utilizzo.
- Node.js, alla versione in [`.node-version`](../../.node-version).
- pnpm, tramite Corepack: `corepack enable`.
- I [prerequisiti di Tauri](https://v2.tauri.app/start/prerequisites/) per la
  tua piattaforma: Xcode Command Line Tools su macOS, oppure Microsoft C++
  Build Tools e WebView2 su Windows.

```sh
git clone https://github.com/zephium-browser/Zephium.git
cd Zephium
pnpm install --frozen-lockfile
pnpm dev
```

Le build di sviluppo usano un proprio profilo `app.zephium.dev`, così non
toccano i dati di uno Zephium installato. Linux non è ancora supportato. Vedi
[CONTRIBUTING.md](../../CONTRIBUTING.md) prima di aprire una pull request.

## Architettura

- Le pagine non fidate girano in WebView native grezze, separate
  dall'interfaccia Svelte privilegiata che disegna il browser.
- Un nucleo Rust gestisce schede, archiviazione, il blocco, le estensioni e gli
  agenti.
- Ogni profilo ha i propri dati dei siti isolati e cronologia, sessione e dati
  delle favicon di proprietà di Zephium.
- Il blocco di rete è nativo e costruito sull'[adblock-rust](https://github.com/brave/adblock-rust)
  di Brave.
- Adattatori interni mirati per Tauri e Wry gestiscono la politica di
  archiviazione, la costruzione delle WebView, le callback e lo smantellamento.

Leggi di più in [docs/architecture.md](../architecture.md) e
[docs/security-model.md](../security-model.md).

## Contribuire

Zephium è mantenuto da una sola persona con una chiara direzione di prodotto,
quindi discuti le modifiche più grandi prima di scriverle.
[CONTRIBUTING.md](../../CONTRIBUTING.md) spiega cosa viene unito e come.
Domande e idee sono benvenute su [Discord](https://discord.gg/tyveTUyEp7).

## Sicurezza

Segnala le vulnerabilità in privato, non in una issue pubblica. Vedi
[SECURITY.md](../../SECURITY.md).

## Licenza

Zephium è concesso in licenza con la
[Mozilla Public License 2.0](../../LICENSE).

Le liste di filtri EasyList ed EasyPrivacy incluse sono usate con licenza
[CC BY-SA 3.0](../../assets/blocker-seed/v1/LICENSE-CC-BY-SA-3.0.txt), e i
filtri e le correzioni rapide di uBlock Origin, non modificati, con licenza
[GPL-3.0](../../assets/blocker-seed/v1/LICENSE-GPL-3.0.txt); vedi
[l'avviso](../../assets/blocker-seed/v1/NOTICE) per l'attribuzione.

Il nome e il logo Zephium non sono concessi in licenza con la MPL.

## Ringraziamenti

Zephium si appoggia a [Tauri](https://tauri.app),
[Wry](https://github.com/tauri-apps/wry),
l'[adblock-rust](https://github.com/brave/adblock-rust) di Brave,
[EasyList](https://easylist.to) e gli
[uAssets](https://github.com/uBlockOrigin/uAssets) di uBlock Origin.
