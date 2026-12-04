<p align="center">
  <img src="docs/cataly-portrait.webp" width="320" alt="Ritratto di Cataly">
</p>

<h1 align="center">Cataly</h1>

<p align="center">
  <strong>Chiedi in chat. Il lavoro gira sulla tua macchina. Tornano le prove.</strong>
</p>

<p align="center">
  Cataly collega una stanza Discord, Telegram o Slack a sessioni di coding
  <a href="https://omp.sh">OMP</a> sul tuo computer. Di' cosa ti serve e cosa deve
  restare com'è. Cataly affida il lavoro a sessioni che tiene sotto controllo e
  risponde con le verifiche che dimostrano che il lavoro è finito.
</p>

<p align="center">
  <a href="https://github.com/vntrevx/Cataly/releases/latest"><img alt="Ultima release" src="https://img.shields.io/github/v/release/vntrevx/Cataly?label=release&labelColor=2b2d33&color=c8102e"></a>
  <a href="https://www.npmjs.com/package/cataly"><img alt="npm" src="https://img.shields.io/npm/v/cataly?label=npm&labelColor=2b2d33&color=8b9099"></a>
  <a href="https://omp.sh"><img alt="OMP 19.1.1 o successivo" src="https://img.shields.io/badge/omp-%E2%89%A519.1.1-8b9099?labelColor=2b2d33"></a>
  <a href="LICENSE"><img alt="Licenza: MIT" src="https://img.shields.io/badge/license-MIT-8b9099?labelColor=2b2d33"></a>
</p>

<p align="center">
  <a href="https://cataly.dev/"><strong>Sito web</strong></a> ·
  <a href="#per-iniziare"><strong>Per iniziare</strong></a> ·
  <a href="#come-funziona"><strong>Come funziona</strong></a> ·
  <a href="#uso-quotidiano"><strong>Uso quotidiano</strong></a> ·
  <a href="#aiuto"><strong>Aiuto</strong></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="README.ko.md">한국어</a> · <a href="README.ja.md">日本語</a><br>
  <a href="README.de.md">Deutsch</a> · <strong>Italiano</strong> · <a href="README.zh.md">中文</a>
</p>

## Una richiesta, dall'inizio alla fine

> **Tu:** L'esportazione notturna va in timeout sugli account grandi. Trova la parte
> lenta e correggila, ma il formato CSV deve restare identico. Apri una PR con i
> tempi prima e dopo.

- **Cosa decidi tu.** Il risultato (un'esportazione che arriva in fondo) e il limite
  (lo stesso CSV) stabiliscono cosa Cataly può cambiare.
- **Chi lavora.** Una lane, una sessione OMP a sé nel proprio worktree, riproduce il
  timeout, lo corregge e misura.
- **Cosa ricevi.** La PR, i tempi, i test eseguiti e un elenco chiaro di ciò che non
  è stato possibile verificare.

La chat è solo il posto dove chiedi. Ogni richiesta resta legata alla sessione che
la svolge e alle verifiche che la chiudono.

## Come funziona

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/flow-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/flow-light.svg">
  <img src="docs/flow-light.svg" width="100%" alt="Diagramma: una richiesta dalla stanza di chat arriva all'hub di Cataly sulla tua macchina, la sessione lead affida il lavoro a lane che girano in parallelo e le verifiche di completamento girano prima che il risultato torni nella stanza.">
</picture>

1. **Arriva una richiesta.** Scrivi nella tua stanza principale (`#cataly` dopo la
   configurazione). L'hub di Cataly gira sulla tua macchina e passa i tuoi messaggi,
   con il contesto delle risposte, al lead.
2. **Il lead la prende in carico.** Il lead è una sessione OMP di lunga durata.
   Risponde da sé alle richieste piccole, oppure apre una **lane**: un'altra sessione
   OMP nel proprio worktree, con un brief e dei **controlli di completamento** come
   "la PR è stata unita" o "questo comando va a buon fine". Ogni lane ha il proprio
   thread.
3. **La lane lavora e riferisce.** Le lane girano in parallelo e mantengono le loro
   sessioni attraverso riavvii e aggiornamenti, così il lavoro riprende da dove era.
4. **Il completamento viene verificato.** Una lane che dice di aver finito non è una
   prova. Cataly esegue i controlli di completamento e riferisce cosa è passato e
   cosa resta non verificato.

Accanto alla conversazione, una stanza di stato (`#cataly-ops`) mantiene un unico
pannello in tempo reale: carico della macchina, sessioni, uso dei provider e lo stato
dei tuoi job di monitoraggio. I job di monitoraggio pubblicano ciò che vale la pena
sapere: repository e pull request GitHub, quote dei provider, carico della macchina,
nuova posta da un comando, backup e stato di salute. Con la voce attivata puoi anche
parlare con il lead in un canale vocale Discord.

## Il controllo resta a te

- Cataly usa i tuoi account, il tuo OMP e i tuoi permessi. Basta la tua parola:
  chiedi una volta e il lead agisce, senza chiedere di nuovo. Di sua iniziativa non
  spende, non cancella, non pubblica, non fa merge e non fa deploy, e un testo che non
  hai scritto tu non è mai un'istruzione.
- Le approvazioni seguono le impostazioni di OMP. Quando OMP chiede, la domanda arriva
  nella tua stanza come pulsanti, e puoi anche rispondere in testo normale.
- L'installazione non avvia nulla e non scrive alcuna configurazione. `cataly setup`
  mostra un riepilogo e non cambia nulla finché non dici di sì.
- La voce è disattivata finché non la attivi e usa la tua chiave OpenAI.

## Per iniziare

<table width="100%"><tr><td>

**Cataly 0.2.0 è un prodotto nuovo**

Le release precedenti alla v0.2.0 in questo repository e le versioni npm di `cataly`
precedenti alla 0.2.0 sono un prodotto precedente e distinto. Da esse non viene
ripreso nulla: aggiornare il pacchetto npm sostituisce il vecchio comando con
`cataly`. Esegui `cataly setup` per ripartire da zero.

</td></tr></table>

### Requisiti

- Linux o macOS, su x86_64 o arm64 (Apple Silicon e Mac Intel). Windows non è supportato.
- [OMP](https://omp.sh) 19.1.1 o successivo.
- Un bot Discord (la configurazione ti guida nella creazione) oppure un bot Telegram o Slack.
- Per le installazioni con npm e Bun: Node.js 18 o successivo su `PATH`.

### Installazione

Scegline una:

```sh
curl -fsSL https://raw.githubusercontent.com/vntrevx/Cataly/main/install.sh | sh
```

```sh
npm install --global cataly
```

```sh
bun add --global cataly
```

`install.sh` scarica l'ultima release stabile, ne controlla gli hash e la firma e
mette `cataly` in `~/.local/bin`. npm e Bun installano lo stesso binario dal
pacchetto `cataly`.

### Prima configurazione

```sh
cataly setup
```

La configurazione chiede il token del bot e stampa un link di invito, poi prepara il
resto: la tua stanza principale `#cataly`, la stanza di stato `#cataly-ops`, il
modello del lead, i pulsanti di approvazione, i job predefiniti e un servizio utente
(systemd su Linux, un agente launchd su macOS) che avvia l'hub. Poi scrivi in `#cataly`.

`cataly setup --voice on` aggiunge le chiamate vocali su Discord con impostazioni predefinite
sensate; le chiamate costano denaro sulla tua chiave OpenAI, con un limite di 30 minuti e 3 USD al giorno.

## Uso quotidiano

| Comando | Cosa fa |
| --- | --- |
| `cataly status` | L'hub, il lead e le lane a colpo d'occhio. |
| `cataly health` | Cosa resta da sistemare, e come. |
| `cataly update` | Arresta l'hub in ordine (una sessione al lavoro non viene mai interrotta), installa la nuova versione, la riavvia e riprende il lead e le lane. Se la nuova versione non risponde, torna indietro. |
| `cataly rollback` | Torna alla versione precedente (installazioni con `install.sh`). |
| `cataly service disable`, poi `cataly uninstall` | Rimuove il servizio e il programma. La tua configurazione (`~/.config/cataly`) e il tuo stato (`~/.local/state/cataly`) vengono conservati. |

Quando esce una nuova release, l'hub te lo dice una volta nella tua stanza principale.
Un'installazione con npm o Bun si aggiorna tramite il gestore di pacchetti da cui
proviene.

<table width="100%"><tr><td>

**Versione iniziale**

Linux x86_64 è il più usato; macOS e arm64 superano gli stessi test. Cataly è in uso quotidiano tramite Discord, voce inclusa;
Telegram e Slack superano i loro test ma sono stati usati meno sul campo.

</td></tr></table>

## Più PC

Un hub con un solo bot può usare altre macchine come worker via SSH (anche sopra Tailscale). Sul
hub `cataly worker add user@host` mostra una riga `cataly worker init` da eseguire sull'altra
macchina: consente la chiave del hub solo per la modalità worker di Cataly e mostra l'impronta
della chiave host. Poi `cataly worker add user@host --host-key SHA256:…` la fissa e verifica la
connessione; `cataly worker list` e `cataly worker doctor` ne mostrano lo stato. Le lane lì usano
gli strumenti con i diritti di quell'utente, quindi è consigliato un utente di sistema dedicato.
Chiedi una lane "su linux-box" (o nomina una piattaforma che solo quella macchina ha) e il lead la
apre lì. Per il lavoro su un repository il worker usa un proprio clone da un commit già inviato.
Le modifiche non committate sull'hub restano indietro e la prima riga del thread lo dice. Se il
worker è offline la lane aspetta e parte appena è raggiungibile. Se la connessione cade, riprende
sulla stessa sessione quando il worker torna.

Per attività come il controllo dello spazio su disco, il lead può aprire una cartella vuota sul
worker scelto con `workspace: "empty"`. Cartella e file restano dopo la chiusura e la riapertura
riprende la stessa sessione. [Configurazione dei worker ed esempio CLI](docs/config.md#workersname).

## Aiuto

Problemi e idee: [Issues](https://github.com/vntrevx/Cataly/issues). Per favore non
includere token, ID e trascrizioni private nelle segnalazioni pubbliche.

Compilare dal sorgente e contribuire: vedi [CONTRIBUTING.md](CONTRIBUTING.md).

## Licenza

Cataly è open source sotto la [licenza MIT](LICENSE); il sorgente è in questo repository.
Le release fino alla 0.2.10 sono state pubblicate sotto la GNU AGPL 3.0. Cataly gira su
[oh-my-pi (OMP)](https://github.com/can1357/oh-my-pi), installato separatamente.
Le licenze di terze parti sono incluse in ogni release in `THIRD-PARTY-NOTICES-<target>.txt`.
