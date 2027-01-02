# Glossary: German → English names in code

Since 23.12.2026 all code in RustyMail is written in English (crates, identifiers,
comments, test names, log messages). This file fixes the English word for every
German technical term that occurs in the code, so that every step of the rename
(#11774, R1–R5) and every new line uses the same words. A new technical term goes in
here **before** it appears in code.

Words follow common mail-client usage (Thunderbird) and the mail RFCs (IMAP 3501/9051,
JMAP 8620/8621, RFC 5322, RFC 5464). Where two candidates existed, the chosen one is
first and the reason follows in one line.

## What is NOT renamed

Persisted names stay byte for byte, otherwise existing devices lose their data:

- The migrations `001`–`016` in `crates/mail-store/src/schema/` are never edited. Since R5
  the tables, columns, indexes and triggers have English names; migration `017_english_names`
  renames them on every device (section "Database (R5)").
- Keyring keys (e.g. `assistent:<id>`), file names in the data directory.
- serde names of stored or exchanged JSON: keep them with `#[serde(rename = "…")]`.
- Values stored in columns (e.g. the source kind `claude_abo`).
- Text the user sees (UI strings, user-facing error messages): German is the default
  language, English the second one. Since I1 (#11774) it comes from `crates/mail-texts`
  (section "Texts and languages (I1)"), and a test fails on a literal a person would read.
- Prompt texts sent to the model, including the JSON field names the model is told
  to produce.

## Test builds

| German | English | Note |
|---|---|---|
| Netz-Wächter (Testbau) | test net guard (`mail_proto::test_net`) | Refuses every host but this machine and named test servers (#11844). `test-support` only. |

## Crate names

| German | English | Note |
|---|---|---|
| `mail-assistent` | `mail-assistant` | |
| `mail-ki` | `mail-ai` | `mail-llm` rejected: Ollama/Anthropic/CLI are all "AI sources" to the user. |
| `mail-abholer` | `mail-fetcher` | `fetchmail` convention: fetch new mail and hand it on once. |
| `mail-beweis` | `mail-provenance` | Proves where a mail comes from; `mail-auth` rejected, it would read as login. |
| Kiste Aufgaben | `mail-tasks` | The tasks of the Wabe, without a user interface. Not `mail_assistant::Task`, see "Tasks (S3)". |
| `mail-proto`, `mail-store`, `mail-sync`, `mail-crypto`, `mail-html`, `mail-core`, `mail-ffi` | unchanged | already English |

## Module / file names (R1 crates)

| German | English |
|---|---|
| `anhang.rs` | `attachment.rs` |
| `bezug.rs` | `reference.rs` |
| `bild.rs` | `image.rs` |
| `imap/metadaten.rs` | `imap/metadata.rs` |
| `protokoll.rs` (log filter) | `logging.rs` |
| `rolle.rs` | `role.rs` |
| `zeitpunkt.rs` | `timestamp.rs` |
| `assistent.rs` | `assistant.rs` |
| `bilderfreigaben.rs` | `remote_content.rs` |
| `entwuerfe.rs` | `drafts.rs` |
| `gegenueber.rs` | `correspondents.rs` |
| `konten.rs` | `accounts.rs` |
| `liste.rs` | `list.rs` |
| `nachholen.rs` | `backfill.rs` |
| `nachrichten.rs` | `messages.rs` |
| `schlummern.rs` | `snooze.rs` |
| `signaturen.rs` | `signatures.rs` |
| `suche.rs` | `search.rs` |
| `warteschlange.rs` | `queue.rs` |
| `anfrage.rs` | `request.rs` |
| `form.rs` | `shape.rs` |
| `pruefung.rs` | `validation.rs` |
| `abo.rs` | `subscription.rs` |
| `fehler.rs` | `error.rs` |
| `klient.rs` | `client.rs` |
| `auswahl.rs` | `selection.rs` |
| `vorgabeschrift.rs` | `default_font.rs` |
| `zeilenhoehe.rs` | `line_height.rs` |
| tests `*_gegen_greenmail.rs` / `*_gegen_stalwart.rs` / `*_nachgeahmt.rs` | `*_against_greenmail.rs` / `*_against_stalwart.rs` / `*_fake.rs` |

## Mail and protocol

| German | English | Note |
|---|---|---|
| Ordner | Folder | Thunderbird's word; IMAP/JMAP "mailbox" is the server object (`Mailbox/get`). |
| Postfach | Mailbox | the whole account's mail store at the server |
| Konto, Konten | Account, accounts | |
| Kontobackend | AccountBackend | |
| Nachricht, Nachrichten | Message, messages | |
| Mail | mail / message | |
| Kopfzeilen (struct) | Headers | `Envelope` (IMAP) rejected: the struct carries flags and size too. |
| Kopf, Kopfzeile, Kopffelder | header, header line, header fields | |
| Körper, Rumpf | Body | |
| Betreff | Subject | |
| Absender | sender; header field `from` | `von`, `von_name` → `from`, `from_name` |
| an / kopie / blindkopie | to / cc / bcc | |
| Empfänger | recipient | |
| Anschrift (name + address) | Address | |
| Adresse (string) | address | |
| Absendername | sender_name | |
| Absenderangabe | SenderInfo | |
| gesendet_am | sent_at | `…_am` → `…_at` throughout |
| Größe | size | |
| Flagge, Flaggen | Flag, flags | |
| Flagge::Gelesen / Markiert / Beantwortet / Weitergeleitet / Entwurf / Gelöscht / Eigen | Seen / Flagged / Answered / Forwarded / Draft / Deleted / Keyword | IMAP system flags (`\Seen`, `\Flagged`, …). |
| gelesen / ungelesen | seen / unread | `seen` for the flag, `unread` for counts (Thunderbird). |
| markiert | flagged | |
| beantwortet | answered | the flag, and `ThreadSummary.answered`: the last message from somebody else has a reply (`answered.rs`). English UI text: “Replied”. |
| Schlüsselwort | keyword | IMAP keyword |
| Flaggenstand | FlagState | |
| Papierkorb leeren | empty the trash (`empty_trash`) | Deletes for good what `TrashContents` lists (#12027); a single mail is only ever moved to the trash. |
| Anhang, Anhänge | Attachment, attachments | |
| Anhangbefund | attachment_check | the stored finding "has attachments yes/no" |
| OhneBefund | Unchecked | |
| eingebettet | inline | Content-Disposition: inline |
| Teil, Teilart | Part, PartKind | MIME part |
| Medientyp, Untertyp | media_type, subtype | |
| Bild, Bilder | Image, images | |
| Bilderfreigabe | RemoteContentPermission (`remote_content`) | Thunderbird: "Allow remote content". |
| Bezug, Bezüge | Reference, references | In-Reply-To / References |
| Kette | chain | the References chain |
| Entwurf, Entwürfe | Draft, drafts | |
| Entwurfsbild / -datei / -dateiinhalt / -felder / -kopf / -kopie / -zeile | DraftImage / DraftFile / DraftFileContent / DraftFields / DraftHeader / DraftCopy / DraftRow | |
| Serverentwurf | ServerDraft | |
| Gespeichert (Neu/Geändert/Unverändert/Übergangen) | Saved (New/Changed/Unchanged/Skipped) | |
| Versand | Submission | JMAP EmailSubmission; the act of sending → `sending` |
| senden, Sendeziel | send, OutgoingServer | Thunderbird: "Outgoing Server (SMTP)". |
| Signatur | Signature | |
| Rohfassung, roh | raw message, raw | |
| Eingang (Ordner) | Inbox | |
| Postausgang | Outbox | |
| Gesendet / Papierkorb / Archiv / Entwürfe (Rolle) | Sent / Trash / Archive / Drafts | RFC 6154 roles |
| Rolle | Role | |
| Pfad | path | |
| Trenner | delimiter | IMAP hierarchy delimiter |
| Elternordner | parent (folder) | `Folder.parent` is the server path, `OrdnerAnsicht.parent_id` the folder id in the same list; JMAP `parentId` |
| gesamt | total | |
| Kennung, Kennungen | id, ids | server-side id of a message (UID or `Email/id`); where a struct already has a local `id`: `server_id` |
| Kennungsliste | IdList | |
| nachricht_id (local message id, "folder/uid") | local_id | beside `message_id` (the Message-ID header) |
| Kennung (server copy of a draft, mail-store) | remote_id | |
| Message-ID | message_id | unchanged |
| Seite | Page | |
| Marke (Seiten-/Abfragemarke) | cursor | `weiter_ab` → `next_cursor` |
| Stand (Ordner beim Server) | SyncState | UIDVALIDITY/UIDNEXT/MODSEQ/JMAP state |
| Änderungsprotokoll (Server) | change log (`ChangeLog`, `LoggedChanges`) | IMAP CONDSTORE/QRESYNC (RFC 7162): what the server says changed since a MODSEQ |
| Zustand | state | JMAP `state` |
| Ungelesen-Zahl des Servers | server's unread count (`AccountBackend::unread`) | IMAP `STATUS (UNSEEN)`, JMAP `unreadEmails` |
| ungelesen, nur beim Server | `unread_at_server` | column since 018: unread mails of a folder that are not on the device. Shown = this + unread here. Not `folders.unread`, which was never filled |
| Ordnerstand (gespeichert) | FolderSyncState | |
| Ordnerzustand (mail-sync) | FolderState | |
| Änderungen | Changes | |
| Bestand | contents; UIDVALIDITY context: epoch | "anderer Bestand" → `UidValidityChanged` |
| Nachschub, nachholen | Backfill, backfill | older mail the caller does not have yet |
| Nachholfrist | backfill_timeout | |
| Rohfund (Da / Weg / AndererBestand) | RawLookup (Found / Gone / UidValidityChanged) | |
| Fundort, Fundorte | Location, locations | |
| Fundlage (Gefunden / NichtDa / Unklar) | Lookup (Found / Absent / Unclear) | |
| Suche, suchen | Search, search | |
| Serversuche, Serverfund | ServerSearch, ServerHit | |
| Treffer, Funde | hit, hits | |
| Befund | finding | |
| Suchform | search_form | the normalised form used for FTS |
| Suchwörter, Suchtext | search_terms, search_text | |
| Ausdruck | expression | |
| Kontonotiz (KannNicht / Leer / Wert) | AccountMetadata (Unsupported / Empty / Value) | RFC 5464 METADATA |
| Metadaten | metadata | |
| Klingel | Notifier | IMAP IDLE / JMAP push; `Watcher` rejected, the core already has `Beobachter`. |
| Meldung (Klingel: Geändert / Still) | Notice (Changed / Quiet) | |
| Stille, stumme Verbindung | silence, silent (`SilenceGuard`) | The connection stands and carries nothing. Not `Quiet`: that is a server with nothing to report. |
| Push-Dienst (App auf dem Handy, z. B. ntfy) | Distributor | UnifiedPush's word: the app that receives pushes for other apps |
| Push-Adresse | PushTarget | where the server sends for this device: address and keys (RFC 8291) |
| Push-Anmeldung | PushSubscription, subscribe / renew / unsubscribe | the JMAP object (RFC 8620 §7.2) at the server |
| Push-Bestätigung | verification, confirm | the code the server sends once to the push address |
| Geräte-Kennung (Push) | push device id | JMAP `deviceClientId`, random, one per installation |
| warten | wait | |
| neu verbinden (hängender Aufbau) | restart_connecting, `Restart` | a connection still being built begins anew; commands already sent are not touched (Bug #2020) |
| das Netz ist wieder da | NetworkReturn | on the phones, while the app is on screen |
| Empfangszeit | `received_at` | when the server took the message in: IMAP INTERNALDATE, JMAP `receivedAt`. Not `sent_at`, which is the sender's Date header |
| automatisch verschickt (Abwesenheitsmail, Systemmail) | `auto_submitted` | the keyword of the header field Auto-Submitted (RFC 3834): `no`, `auto-replied`, `auto-generated`, … Column since 020 |
| Empfangszeit und `auto_submitted` einer Mail | Arrival (`fill_in_arrivals`) | filled in after a sync for mail stored before 020 |
| Abgleich, abgleichen | Sync, sync | |
| Neu laden, „Jetzt abgleichen“ (Knopf am Konto) | sync_account; in the UIs account sync | one press: queue first, then every folder kept fresh (#11907). `reload` stays the word for reading the local list again. |
| laufend gehaltene Ordner | folders_kept_fresh | the folders synced at least once, plus "Gesendet"; the watcher and the account sync walk them |
| abgeglichen_am | synced_at | |
| Warteschlange | Queue | |
| Auftrag (Warteschlange) | Job | |
| unterwegs (verschoben, Server weiß es noch nicht) | OnTheWay | a sync does not write these messages back (#2005) |
| abgelehnter Umzug | RefusedMove | the server said no `MAX_ATTEMPTS` times; the message comes back and the person is told (`Event::MoveRefused`, `RefusedMoves`, `retry_move`) |
| Lücke | gap (`close_gaps`) | at the server, not on the device, and no sync asks for it any more (#2006); mail that is not backfilled yet is none |
| Loch | hole (`first_hole`) | a UID the last sync skipped; the next one looks again from there |
| AusstehendeOperation | PendingOperation | |
| FlaggeSetzen / Verschieben / Senden (PendingOperation) | SetFlag / Move / Send | serde names stay German (stored in the table `queue`, was `ausstehend`) |
| InGesendetAblegen | CopyToSent | serde name stays |
| Zurueckholen | MoveBack | brings a message back from a folder where its UID is unknown; serde name stays |
| Mengen / anlegen (union-find in threading) | DisjointSets / make_set | |
| Vorgehen (Nichts / AbUid / SeitModseq / VonVorn) | SyncPlan (Nothing / FromUid / SinceModseq / FromScratch) | |
| Gespräch, Faden | Thread | the code, the tables (`threads`) and JMAP already say thread; `Conversation` rejected to avoid two names for one thing |
| Gesprächsschlüssel | thread_key | |
| Gruppierung, gruppieren | Grouping, group | |
| Zuordnung, zuordnen | Assignment, assign | |
| zusammenlegen | merge | |
| Eingang (mail-sync threading input) | ThreadInput | |
| BekannteGespräche | KnownThreads | |
| Schlummer, schlummern | Snooze, snooze | |
| Weckzeit, geweckt | wake_at, woken | |
| fällig | due | |
| Sortierung | sort_order | |
| Zeitfolge (NeuesteZuerst / ÄltesteZuerst) | TimeOrder (NewestFirst / OldestFirst) | |
| Listenfilter, Listenmarke | ListFilter, ListCursor | |
| Gegenüber | Correspondent | person one has written with |
| Zeile (DB row) | Row | `KontoZeile` → `AccountRow`, `Nachrichtenzeile` → `MessageRow`, … |
| Zeile (text) | line | |
| Nachrichtendetail | MessageDetail | |
| Speicher | Store | |
| Speicherfehler | StoreError | |
| Wanderung, Wanderungen | Migration, migrations | |
| Datenbank | database | |
| Tabelle, Spalte, Zelle | table, column, cell | |

## Connection, login, security

| German | English | Note |
|---|---|---|
| Zugang | ServerAccess | holds host, port, user, secret — more than `Credentials` |
| Benutzer | username | |
| Geheimnis | secret | password or access token |
| Passwort | password | |
| Anmeldung, anmelden | login, log in | |
| Anmeldeart | AuthMethod | |
| Verschlüsselung (Tls / Starttls) | TlsMode (Tls / Starttls) | Thunderbird: "connection security"; `TlsMode` says what it is in code |
| Verbindung, verbinden | Connection, connect | |
| Sitzung | Session | |
| Sitzung (JMAP session document, mail-proto) | ServerSession | `Session` is the IMAP connection |
| Antwort (OAuth redirect) | AuthorizationResponse | |
| Befehl | Command | |
| Antwort (Server, Modell) | Response | |
| Antwort (Mail) | Reply | |
| Anfrage | Request | |
| Tokenquelle | TokenSource | |
| Tokenantwort | TokenResponse | |
| Anbieter | Provider | OAuth/mail provider |
| Anbieterdaten | ProviderConfig | |
| Rückkehr | Callback | OAuth loopback redirect |
| Herausforderung, Verifizierer | challenge, verifier | PKCE |
| Code tauschen | exchange_code | |
| erneuern | refresh | |
| Zertifikat | certificate | |
| Vertrauen (Plattform / Ungeprüft) | Trust (Platform / Unverified) | |
| Einrichtung (TLS/HTTP) | config | |
| Klient | Client | |
| Tresor | Keyring | OS secret store; `Vault` rejected (HashiCorp), `Keychain` is Apple's name |
| Kern | Core | |
| Protokoll (IMAP/JMAP) | protocol | |
| Protokoll (Log) | log | |
| Protokollfehler | ProtocolError | |
| gesprächig (Log-Ziel) | verbose | `GESPRAECHIGE_ZIELE` → `VERBOSE_TARGETS` |
| Zeitpunkt | timestamp | |
| Prüfsumme | checksum | |
| Frist | timeout | |
| Fehler | Error | |
| Ergebnis (`type Ergebnis<T>`) | `Result<T>` | |
| Kryptofehler, Prüfergebnis | CryptoError, Verification | |

## Assistant (mail-assistant, mail-ai)

| German | English | Note |
|---|---|---|
| Einrichtung (assistant cannot be set up) | Setup | error variant; TLS/HTTP `Einrichtung` stays `config` |
| Abgebrochen (output cut at the token limit) | Truncated | |
| Dienst (Anthropic/Ollama service) | Service | |
| KeinSchluessel / KeinGuthaben | MissingKey / NoCredit | |
| Ergebnis (claude CLI JSON result) | CliResult | not `Result`, which std uses |
| programm_finden | find_program | |
| Assistent | Assistant | |
| Assistentfehler | AssistantError | |
| KI | AI | |
| Quelle | Source | where the assistant thinks (Anthropic, Ollama, Claude CLI); `Provider` is taken by OAuth |
| Quellzeile | SourceRow | |
| ClaudeAbo, Abo | ClaudeSubscription, subscription | stored value `claude_abo` stays |
| Aboprogramm | SubscriptionCli | the installed `claude` program |
| Anmeldestand | LoginStatus | |
| Ollamaadresse, Adresshinweis | OllamaAddress, AddressHint | |
| Modell | model | |
| Vorgabemodell | DEFAULT_MODEL | |
| Auftrag (Assistent: Zusammenfassen / Antworten / Ordner) | Action (Summarize / Reply / Folder) | `Task` is the extracted to-do; serde tags stay German |
| Auftragsart | ActionKind | |
| Aufgabe | Task | |
| Termin | Appointment | `Event` is taken by core events |
| Vorschlag | Suggestion | |
| Mailinhalt | MailContent | |
| Zusammenfassung, zusammenfassen | Summary, summarize | |
| Antwort vorschlagen | suggest a reply | |
| zitiert oder weitergeleitet (in der Anfrage ans Modell) | quoted | `Message.quoted`, serde `zitat`: what stands below the sender's own words (`thread::split_quoted`) |
| Antwortziel | reply target | the message a reply or a suggested reply answers: the last expanded one, else the last |
| Vorschlag ändern, überarbeiten | revise | `Action::ReviseReply`, `assistant_revise_reply`; `Rephrase` is for the human's own text |
| Anweisung (an den Assistenten) | instruction | one of a round of revising; a `hint` goes with the first request |
| Rechtschreibung prüfen | proofread | spelling, grammar and punctuation of the own text |
| Umformulieren, Richtung | rephrase, Tone | `Shorter`, `Friendlier`, `MoreFormal`, `MoreCasual`, `Clearer` |
| eigener Text | own text | what the human wrote: without quote and signature |
| Überarbeitung (Zeilen, Plan, übernehmen) | revision (`RevisionLine`, `RevisionPlan`, `apply_revision`) | a proofread or rephrased text on its way back into the document |
| Lücke | gap | `[Datum]`, what only the human knows |
| Übernehmen auf dem Handy | `own_text`, `revise_document`, `document_gaps` | the same rules over the FFI; `DocumentRange` counts UTF-16 units |
| Bildmarke | image marker | `[[1]]`, stands for an image in the text that goes out |
| Vorrede | preamble | "Hier ist dein Text:", never part of an answer |
| Form | Shape | the expected shape of model output; `schema.rs` already exists |
| Formfehler | ShapeError | |
| Prüfung, prüfen | Validation, validate | |
| bereinigen | sanitize | |
| Einwilligung, einwilligen, entziehen | Consent, grant consent, revoke | |
| Hinweis | hint | |
| Startskript, Wechsler | launcher script, launcher | |
| Gedächtnis | memory | |
| durchgelassen (Umgebung) | PASSED_THROUGH | env vars let through to the CLI |
| feste Umgebung / feste Orte | FIXED_ENV / fixed locations | |
| Heimorte | home locations | |
| Guthaben | credit | |

## HTML rendering (mail-html)

| German | English | Note |
|---|---|---|
| Abstand (page margins) | Margins | |
| Empfang (image still loading) | Pending | |
| Abbild (example) | snapshot | env var `BILD` and cache key `abbild` stay |
| Darstellung, darstellen | Rendering, render | |
| Zeichner, zeichnen | Renderer, paint | |
| Auftrag (Zeichnen) | RenderRequest | |
| Kachel, Kacheln | Tile, tiles | |
| Auffrischung | Refresh | |
| Auswahl, Auswahlschritt | Selection, SelectionStep | |
| Ort (unter dem Zeiger) | HitTarget | |
| Verweis | Link | |
| Ziel (Verweis) | target / href | |
| Vorgabeschrift | DefaultFont | Thunderbird: default font |
| Gattung (Serifenlos / MitSerifen) | GenericFamily (SansSerif / Serif) | CSS generic font family |
| Ersatzschriften | fallback fonts | |
| Schrift, Schnitt, Familie | font, face, family | |
| Metriken | Metrics | |
| Zeilenhöhe | line height | |
| WieFreetype / wie Gecko | LikeFreetype / like Gecko | |
| Breite, Höhe, Rand, Abstand | width, height, margin, spacing | |
| dunkel, dunkler Grund | dark, DARK_BACKGROUND | |
| Skala | scale | |
| Raster, rastern | raster, rasterize | |

## Fetcher (mail-fetcher, R2)

Stored on the mail server and therefore unchanged: the METADATA key `abholer`, the
entries `stand-<claim id>`, the field names inside their values (`kennung= geraet=
kanal= seit= vorgaenger=`, `bestand= bis= offen= unklar=`), and the Message-ID
`nanohive-<action id>@rustymail` of a saved reply. Error texts for people stay German.

| German | English | Note |
|---|---|---|
| Abholer, abholen | fetcher, fetch | the device that passes new mail on to the service |
| Kontoname | account_name | the account's name at nanohive |
| Eingang | inbox | module `eingang` → `inbox` |
| Eingangsstelle | InboxPosition | how far the inbox is seen: path, UIDVALIDITY, cursor, pending, known |
| Eingangsmail | InboxMail | |
| Merkmal | fingerprint | checksum of a few header fields, recognises a mail under a new id |
| Eingangsrunde | InboxRound | what one round changed |
| Eingangspost | InboxMessage | |
| Eingangslesung (Post / Weg / NeuNummeriert) | InboxRead (Message / Gone / Renumbered) | |
| neu nummeriert | renumbered | new UIDVALIDITY |
| offen (Mail) | pending | found, not yet handed over |
| bekannte | known | handed over or set aside |
| erledigt | done | |
| vormerken (Stelle beim Einschalten) | initial_position | |
| Runde | Round | one pass: ask the claim, find new mail, hand over |
| Marke (Abholer) | Claim | which device fetches an account; private METADATA entry |
| Markenstand (Unbekannt / Aus / An) | ClaimState (Unknown / Off / On) | |
| Einschaltung (An / Belegt / OhneMarke) | ClaimAttempt (Claimed / Taken / Unsupported) | |
| Einschaltung (i64 in Abholkonto) | activation | changes with every switch-on |
| gilt (Marke) | is_valid | |
| Vorgänger | predecessors | claims this one replaced |
| einschalten / ausschalten | switch_on / switch_off | module `schalten` → `switch` |
| Wunsch | SwitchOnRequest | |
| Eingeschaltet | SwitchedOn | |
| Übernahme, übernehmen | Takeover, take over | another device fetched until now |
| Fehlschlag (Belegt / OhneMarke / Marke / Angefangen / Zurückgenommen) | SwitchOnError (Taken / NoClaim / Claim / Incomplete / RolledBack) | |
| druckbar | printable | |
| Übergabe, übergeben | handover, hand over | passing one mail on to the service |
| Übergabestand | HandoverState | what is handed over, stored at the server for the next device |
| hinterlegen | store | write the HandoverState to the server |
| abgeben | hand_over | the last HandoverState when the own claim is gone |
| Erbe, erben | Inheritance, inherit | taking over the HandoverState of a predecessor |
| unklar, Unklare | unclear, UnclearMail | maybe handed over; a person checks |
| Regeln | Rules | module `regeln` → `rules` |
| Abschluss (Übergeben / Weg / Beiseite) | Completion (HandedOver / Gone / SetAside) | |
| Abholkonto | FetchAccount | |
| Speicher (Trait des Dienstes) | Store | the service's storage for one account |
| Störung | RulesError | |
| Gedächtnis | Memory | state between two rounds |
| Beginn (Runde / Aus / Wartet / Geerbt) | Start (Round / Off / Waiting / Inherited) | |
| Freigabe | Permit | permission for ONE attempt |
| unterwegs | in_flight | a request with this mail may have gone out |
| darf hinaus | may_hand_over | |
| abgelöst | superseded | |
| Postfach (Trait) | Mailbox | the mail server as the rules need it |
| Serverpostfach | ServerMailbox | |
| Postfachfehler (Anmeldung / Unerreichbar / GehtNicht) | MailboxError (Login / Unreachable / Failed) | |
| Anschluss | Connection | |
| Eingangsort (Inbox / NachRolle) | InboxLocation (Inbox / ByRole) | |
| Verbinder | Connector | |
| Frist, lange Frist | TIMEOUT, LONG_TIMEOUT | |
| ohne Geheimnis | without_secret | |
| Entwurf (fetcher) | Draft | module `entwurf` → `draft` |
| Antwort | Reply | |
| Antwortablage (Abgelegt / Unklar) | SaveOutcome (Saved / Unclear) | |
| ablegen | save | put a draft into "Drafts" |
| Lage (Da / NichtDa / Unklar), liegt | Presence (Present / Absent / Unclear), presence | |
| Aktion | action | nanohive's id for one approved reply |
| Antwortbetreff | reply_subject | |
| einzeilig | single_line | |
| Signaturblock | signature_block | |
| Eingabe (Fehler) | InvalidInput | |
| Testpostfach | TestMailbox | |

## Provenance (mail-provenance, R2)

`trust.rs` is a verbatim copy of nanohive-mail's file and stays as it is.

| German | English | Note |
|---|---|---|
| Absenderprüfung | sender verification | |
| Beweis, beweisen, bewiesen | proof, prove, proven | |
| Schreiber | Writer | the server that wrote the `Authentication-Results` |
| Ergebnis (Authentication-Results) | AuthResult | one `method=result` entry |
| Verfahren / Urteil / Eigenschaft | method / result / property | RFC 8601 |
| Feld, Felder (Kopf) | field, fields | |
| streng gelesen | strict | |
| Leser | Reader | |
| Gegenleser | cross reader | the second, independent reader in the fuzz crate |
| angemeldet (Absender) | authenticated | submission on 465/587 or JMAP |
| Umschlag | envelope | SMTP MAIL FROM |
| stillgelegt (Schlüssel) | disabled | |
| Schutzregel | safeguard | |
| Probe, Proben | sample, samples | test mails in `samples*/` |
| Kollege | colleague | a sender with an account on the same server (samples) |

## Core and apps (R2–R4, for reference)

| German | English | Note |
|---|---|---|
| Ereignis, EreignisHörer | Event, EventListener | |
| Beobachter | Watcher | |
| Ansicht (KontoAnsicht, …) | Info (AccountInfo, …) | not `View`: in SwiftUI/Compose a View is a piece of screen (R3) |
| Schreibdokument, Block, Lauf, Bewahrt | ComposeDocument, Block, Run, Preserved | |
| Zitat | Quote | |
| Schreibmaske | compose form | where a mail is written, in the reading column |
| Zitatgrenze | quote boundary | `zitat_beginn`: where the own text ends and the signature goes |
| Einschub (an der Zitatgrenze) | boundary slot | what the compose form shows there: the signature |
| Zitat einklappen | fold the quote | Gmail: "trimmed content" |
| Fußzeile (der Maske) | footer | |
| Gesundheit (AnmeldungNötig) | Health (LoginRequired) | |
| Registrierung | registration | OAuth client ids |
| Rückweg | LoopbackListener | |
| Absenderbild | SenderAvatar | |
| neue Post | new mail | |
| ziehen | drag | |
| Mehrfachauswahl, Auswahl (Gesprächsliste) | multi-select, selection | Thunderbird: "select multiple messages" |
| Auswahlleiste (über der Liste) | selection bar | |
| Ziel (einer Aktion: Ordner + Gespräche) | ActionTarget, `target` | not the link target (`href`) |
| Teilergebnis („2 von 3 …“) | BatchOutcome | |
| Häkchen | checkmark | |
| Werkzeugleiste | toolbar | |
| Einstellungen | Settings | |
| Benachrichtigung | Notification | |
| Verlauf (Gespräch als Zeitleiste) | Timeline | |
| Tageszeile | DayRow | the date between messages of different days |
| Reihenfolge (älteste/neueste zuerst) | ReadingOrder (OLDEST_FIRST, NEWEST_FIRST) | |
| Ort der Anhänge (über/unter der Mail) | AttachmentPlace (above, below) | per device, file `attachment_place`; iOS and Android (#12060) |
| Mailschrift | MailFont | the font for mails that name none |
| Anzahl (in der Liste) | CountBadge | |
| gelesen/markiert setzen (Auswahlleiste) | ListFlags, FlagActions (`setSeen`, `setFlagged`) | |
| Ordnerbaum (Schublade) | folderTree, TreeRow (level) | subfolders below their parent, from the core’s `parent_id` |
| Ziel beim Verschieben („Verschieben nach“) | filing place (`filingPlaces`, `FilingPlace`) | a folder mail can be moved to, with what it sits in: desktop and Android indent it, an iOS menu names the whole path |
| Anzeige-Feld an einer offenen Nachricht | view panel (`ViewPanel`, `view_panel.rs`), opened by the view button | images, signature, history and plain view in one place; takes no room while closed (#12048) |
| Zeile/Feld zwischen Kopf und Mail (Desktop) | `view_bar`, its buttons `Choice` | closed: one line if images are blocked, otherwise nothing; open: the view panel (#12048) |
| Knopf im Anzeige-Feld | PanelChip | Android: small buttons side by side, above them one line (`panelNote`) (#12053) |
| Wischen in der Mailliste | swipe (`SwipeRow`); the row with its buttons showing is the `OpenRow` | Android, as iOS’ `swipeActions`: short opens the buttons, far runs the outer one (`SwipeEnd`) (#12053); what a row offers are its `SwipeSides`, an action that `asks` leaves the row where it is (#12070) |
| Menü einer Mailzeile | `RowMenu`, its state `RowMenuStep` | holding a row on Android, as iOS’ `contextMenu`; `RowTouch` is what tap, circle and holding do (#12058) |
| Zeile „Bilder gesperrt“ | `BlockedImages` | the only part of it that shows without being opened |
| Spam-Ordner | spamFolder | found by the core’s `folder_for_role(…, Spam)`, also by name (`Junk`) |

## Core (mail-core, R3)

These are the names the apps see through UniFFI, so a name that already means something on
a platform is avoided. Kotlin and Swift import the core into the same scope as SwiftUI,
Compose and the JDK, and a clash there makes the app ambiguous or silently picks the wrong
type. The Kotlin package of the bindings is `de.rustymail.core` (was `de.rustymail.kern`).

`…Ansicht` becomes `…Info`, not `…View`: in SwiftUI and Compose a View is a piece of screen,
and the apps' own screens would carry the same names once they are English.

Stored and therefore unchanged: the JSON of `ConnectionSettings` in the accounts table
(field and variant names kept with `#[serde(rename)]`: `benutzer`, `verschluesselung`,
`jmap_sitzung`, `anmeldeart`, `anbieter`, `Passwort`), the keyring keys `konto:<id>:zugang`,
`assistent:<id>` and `versand:<draft id>`, the database file `postfach.sqlite3`, the
assistant's working folder `assistent-leer`, the test provider file `testanbieter.json`.
User-facing texts (`CoreError` and `AssistantError` messages, `assistant_error_text`) stay
German.

| German | English | Note |
|---|---|---|
| `Abschnitt` | `TextSection` | not `Section`: SwiftUI `Section` |
| `Absenderbild` | `SenderAvatar` |  |
| `Adresse` | `Address` |  |
| `Anbieter` | `Provider` |  |
| `Angemeldet` | `LoginResult` | outcome of a browser login |
| `AnhangAnsicht` | `AttachmentInfo` |  |
| `Anhanginhalt` | `AttachmentContent` |  |
| `Anmeldeart` | `AuthMethod` |  |
| `Assistentauftrag` | `AssistantAction` |  |
| `Assistentlage` | `AssistantState` |  |
| `Assistentquelle` | `AssistantSource` |  |
| `Assistentstand` | `AssistantResult` | one action: running, its result, or an error |
| `Ausrichtung` | `TextAlign` | not `Alignment`: SwiftUI and Compose `Alignment` |
| `Auszeichnung` | `TextStyle` |  |
| `Beobachter` | `Watcher` |  |
| `Beobachtung` | `Watch` | a running watcher; dropping the last reference ends it |
| `Bild` | `ComposeImage` | not `Image`: SwiftUI and Compose have `Image` |
| `Bilderfreigabe` | `RemoteContentPermission` |  |
| `Bilderstand` | `RemoteContentState` |  |
| `Block` | `Block` |  |
| `Blockart` | `BlockKind` |  |
| `Browseranmeldung` | `BrowserLogin` |  |
| `Datei` | `DraftFile` | not `File`: `java.io.File` |
| `Dokument` | `MailDocument` | not `Document`: SwiftUI `Document` in newer SDKs |
| `Einfuegung` | `Insertion` |  |
| `Eingebettet` | `EmbeddedImage` |  |
| `Einrichtung` | `CoreConfig` | what the app passes to `Core::new` |
| `Entwurf` | `Draft` |  |
| `Entwurfsinhalt` | `DraftContent` |  |
| `Ereignis` | `Event` |  |
| `EreignisHoerer` | `EventListener` |  |
| `Faltung` | `QuoteFold` | what of a message may be folded (the quoted history) |
| `Fehler` | `CoreError` | not `Error`: `Swift.Error`, `kotlin.Error`; Kotlin sees `CoreException` |
| `Gesundheit` | `Health` |  |
| `Inlinebild` | `InlineImage` |  |
| `Kern` | `Core` | module `core` |
| `Koerper` | `Body` |  |
| `Kontoaenderung` | `AccountChange` |  |
| `KontoAnsicht` | `AccountInfo` | `…Info`, see below |
| `Kontoeinstellungen` | `AccountSettings` |  |
| `Kontoentwurf` | `NewAccount` | what the app passes to create an account |
| Bereich (eines Kontos: privat, geschäftlich) | `AccountArea` (Private / Business), `area` | #12062, stored as `private` / `business`. Not `space`: that is the Wabe's word for where records lie, and an area is mapped to one later. |
| `Lauf` | `Run` |  |
| `Listenfilter` | `ListFilter` |  |
| `Nachgeholt` | `BackfillResult` |  |
| `NachrichtAnsicht` | `MessageInfo` |  |
| `NeueNachricht` | `NewMessage` |  |
| `Ollamaangabe` | `OllamaAddressInfo` |  |
| `OrdnerAnsicht` | `FolderInfo` |  |
| `Ordnerrolle` | `FolderRole` |  |
| `Ordnervorschlag` | `FolderSuggestion` | `None` where no folder fits; `name` is the whole path, "Kunden / Müller" |
| Sorte der Mail (Feld `kategorie`) | `Kind`, `mail_kind` | what the model says the mail is; may settle the suggested folder |
| Archiv nach Jahren ("Archive / 2026") | `YearArchive` | the date of the mail picks the year, not the model |
| Ordnername auf der Leitung (`M&APw-ller`) | wire name (`mailbox_name.rs`: `decode`, `encode`) | IMAP's modified UTF-7; `Folder.name` is the readable name, `Folder.path` stays as the server wrote it |
| Jahresordner ("Archiv / 2024") | year folder | the folder of one year right below the archive; `year_folder.rs` files into it and creates it |
| ablegen (ins Archiv) | file (`filing_year`, `filed_in`) | into the archive means: into the year folder of the mail's own date |
| `Protokoll` | `MailProtocol` | not `Protocol`: Swift metatype `.Protocol` |
| `Rueckweg` | `LoopbackListener` |  |
| `Schreibart` | `ComposeKind` |  |
| `Schreibblock` | `ComposeBlock` |  |
| `Schreibdokument` | `ComposeDocument` |  |
| `Schreibvorlage` | `ComposeTemplate` |  |
| `Schriftgroesse` | `FontSize` |  |
| `Sendeauftrag` | `OutgoingMail` | the mail the user sends, recipients as typed |
| `Signatur` | `Signature` |  |
| `Signaturart` | `SignatureKind` |  |
| `Signaturbild` | `SignatureImage` |  |
| `Sortierung` | `SortOrder` |  |
| `Suchergebnis` | `SearchResult` |  |
| `Suchtreffer` | `SearchHit` |  |
| `Textstueck` | `TextPiece` |  |
| `ThreadSeite` | `ThreadPage` |  |
| `ThreadZeile` | `ThreadSummary` | one row of the thread list; `ThreadRow` is mail-store's |
| `Tresor` | `Keyring` |  |
| `Verbindungsdaten` | `ConnectionSettings` |  |
| `Verschiebung` | `MoveReceipt` | what undo needs after a move |
| — | `PreviousSnooze` | the wake time a message had before it was snoozed again; new, never had a German name |
| `Verschluesselung` | `TlsMode` |  |
| `Zitat` | `Quote` |  |
| `Ergebnis<T>` | `Result<T>` | `type Result<T, E = CoreError>`, so `Result<T, E>` keeps working |
| Konto anlegen / bearbeiten / entfernen | `create_account` / `edit_account` / `remove_account` | |
| Assistent … (`assistent_zusammenfassen`, …) | `assistant_…` (`assistant_summarize`, …) | |
| Bilderfreigabe (Keine / Sofort / NichtBestätigt) | RemoteContentPermission (NotAllowed / Allowed / Unverified) | `None` would clash with `Option::None` |
| Gesundheit (Gut / Wacklig / Kaputt / AnmeldungNötig) | Health (Good / Degraded / Broken / LoginRequired) | `Ok` would clash with the prelude |
| Schreibart (Neu / Antworten / AllenAntworten / Weiterleiten) | ComposeKind (New / Reply / ReplyAll / Forward) | |
| Sendestelle (Eingeliefert, …) | SendStage (Submitted, …) | how far sending got before a crash |
| Postamt, Postbuch | PostOffice, NewMailLedger | the watcher's delivery of new mail |
| Assistentbuch | AssistantLedger | per-thread assistant state in memory |
| Zitatgrenze, Verlauf | quote start, quoted history | `zitat_beginn` → `quote_start` |
| Gegenüber (Ordnersicht) | Correspondent (FolderOwner) | whose folder, for the names in the list |
| Taschentresor (tests) | PocketKeyring | in-memory keyring of the tests |

## Desktop app (apps/desktop, R4)

The desktop app's own names. Words the core already fixed (R3) are used as they are.
Stored words (the files in the data directory and what is written in them) stay
German; see "What is NOT renamed".

### Module files

| German | English | Note |
|---|---|---|
| `absenderbild.rs` | `sender_avatar.rs` | |
| `altlast.rs` | `legacy_cleanup.rs` | what the old nanohive link left behind |
| `assistent.rs` | `assistant.rs` | "Summarize" in the reading view |
| `assistent_seite.rs` | `assistant_settings.rs` | the settings page "Assistent" |
| `benachrichtigung.rs` | `notification.rs` | |
| `bereiche.rs` | `pane_widths.rs` | widths of the folder sidebar and the list |
| `bilderfreigabe.rs` | `remote_content.rs` | |
| `blaettern.rs` | `paging.rs` | the list down to the oldest mail |
| `browseranmeldung.rs` | `browser_login.rs` | |
| `einstellungen.rs` | `settings.rs` | |
| `entwuerfe.rs` | `drafts.rs` | |
| `farbschema.rs` | `color_scheme.rs` | |
| — | `folder_review.rs` | the list of suggested folders for several conversations; new, never had a German name |
| `klappen.rs` | `sidebar_collapse.rs` | |
| `konto_einrichten.rs` / `konto_passwort.rs` | `account_setup.rs` / `account_password.rs` | the command-line subcommands keep their German names |
| `lesetext.rs` | `selectable_text.rs` | |
| `listenwahl.rs` | `list_options.rs` | filter and sort the list |
| `mailschrift.rs` | `mail_font.rs` | |
| `markieren.rs` | `text_selection.rs` | selecting and copying in the original view |
| `rechtsklick.rs` | `context_menu.rs` | |
| `signatur.rs` | `signature.rs` | |
| `tresor.rs` | `keyring_store.rs` | secrets split over several Windows Credential Manager entries |
| `verlauf.rs` | `timeline.rs` | |
| `verweis.rs` | `link.rs` | the prompt before a link opens |
| `ziehen.rs` | `drag.rs` | |
| Maus im Editor | `editor/pointer.rs` | #11905: caret, drag, context menu, middle click |
| formatiert kopieren (Leseansicht) | `formatted_copy.rs` | #11971: HTML besides the text in the clipboard |
| einzeiliges Feld | `text_field.rs` | #11979: gpui-component's `Input` with the primary selection; every one-line field is built with it |
| `editor/ablage.rs`, `editor/flaeche.rs`, `editor/leiste.rs` | `editor/clipboard.rs`, `editor/surface.rs`, `editor/toolbar.rs` | |

### Types, actions and key contexts

| German | English | Note |
|---|---|---|
| `Postfach` (main view) | `Mailbox` | also the key context `Postfach` → `Mailbox` |
| `Schreibfeld`, `Schreibrahmen`, `Ausklapp` (key contexts) | `ComposeField`, `ComposeFrame`, `Dropdown` | names in code; no key bindings are stored |
| `SucheOeffnen`, `Rueckgaengig`, `Beenden` | `OpenSearch`, `Undo`, `Quit` | GPUI actions |
| `Schreibmaske` | `ComposeForm` | where a mail is written |
| `Farbmodus` (Hell / Dunkel / System) | `ColorMode` (Light / Dark / System) | stored as `hell` / `dunkel` |
| `Farbschema` (Standard / Bienenstock) | `ColorScheme` (Standard / Beehive) | stored as `standard` / `bienenstock`; the label "Bienenstock" is user text |
| `Bereiche`, `Rand` (Leiste / Liste) | `PaneWidths`, `Edge` (Sidebar / List) | stored as `leiste …` / `liste …` |
| `Klappzustand` | `CollapseState` | stored as `auf …` / `zu …` |
| `Benachrichtigungen` | `Notifications` | stored as `an` / `aus` |
| `Glied` (of the timeline) | `Item` | a message, a day row or a bundle |
| `Bündel` | `Bundle` | messages folded together in the timeline |
| `Schluesselbund` | `SystemKeyring` | the app's `mail_core::Keyring` |
| `Verteilt`, `Rohspeicher`, `Systemspeicher` | `Distributed`, `RawStore`, `SystemStore` | |
| `Taschentresor`, `Wegwerf` (tests) | `PocketKeyring`, `Disposable` | |
| `Listenwahl`, `Sortierung` | `ListOptions`, `Sorting` | not `ListFilter`: that is the core's filter enum |
| `Bereich` (of the settings) | `Section` | a page on the left of the settings |
| `Quellwahl` | `SourceChoice` | where the assistant gets its answers |
| `Kanalhörer` | `ChannelListener` | |
| `Symbole` (`EditorSymbole`, `MailSymbole`) | `Icons` (`EditorIcons`, `MailIcons`) | |
| `Ziehen` | `Drag` | selection, dragging, undo and snooze of the list |
| Vorschlagsliste (Ordner für mehrere Gespräche) | `FolderReview` | one row per selected conversation; not "batch": every conversation is its own request |
| Zeile der Vorschlagsliste: Antwort / Entscheidung | `Answer` / `Decision` | what the assistant said / what the person did with it |
| Übernehmen / Überspringen (eines Vorschlags) | accept / skip | |
| Verschiebung in mehrere Ordner, je Ordner ein Teil | `Part` | one click, one undo, one `MoveReceipt` per part |
| Rückweg (was „Rückgängig“ braucht) | `WayBack` | moves by receipt, deleted drafts by id |
| Entwurf beiseitelegen, zurückholen | `set_draft_aside`, `bring_draft_back` | deleted from the list with undo; "discard" from the form has no way back in the store (`finish_draft`) |
| unterwegs (Zeile, die gerade verschoben wird) | `leaving` | the store may still have it, the list does not show it |
| `Links`, `Eingabe` (editor actions) | `Left`, `Enter` | not `Input`: that is gpui-kit's key context |
| `Quellwahl::ClaudeAbo` | `SourceChoice::ClaudeSubscription` | the core's `AssistantSource::ClaudeAbo` is `ClaudeSubscription` since R5 |

### Words used throughout the desktop code

| German | English | Note |
|---|---|---|
| `dies` (the entity in a closure) | `this` | |
| `kern` | `core` | |
| Stand / Zustand | state / status | two words, so they never meet in one scope |
| Meldung / Nachricht / Benachrichtigung | notice / message / notification | `Meldung` is a sentence shown to the user, a `Nachricht` is a mail |
| Leiste | bar; `sidebar` (pane widths, main view); `toolbar` (editor) | |
| Zeile | row (list); line (text, files) | |
| Stelle | position | |
| Knopf | button | |
| Fläche | surface | |
| Ablage | clipboard (editor); `filing` (the main view's `Drag` state); `attachment_row` (attachments) | |
| primäre Auswahl (Mittelklick) | primary selection | the second clipboard of X11 and Wayland, their own name for it |
| Ausgewähltes (Text und HTML) | `Selected` | #11971: what the original view hands over for copying |
| Datenkontrolle (Wayland-Protokoll) | data-control | `ext_data_control_manager_v1` and its predecessor `zwlr_data_control_manager_v1`: a program sets the clipboard without a window of its own |
| Weg in die Zwischenablage | `Way` | #11988: how a copy is offered here (ext, wlr, X11); without one, GPUI writes the text |
| Mitrollen (Ziehen über den Rand) | edge scroll | #11905; gpui-base calls the timer behind it `AutoScroll` |
| Link-Vorschlag | link suggestion | #11905: the target read from the selected text |
| Verlauf (quoted earlier mails) | history | not the timeline, that is `timeline.rs` |
| Tag | day | |
| Ziel | target | |
| Vorgabe | default | |
| Verweis | link | |
| Kachel | tile | |
| Treffer | hits | |
| offen / zu | is_open / closed | |
| zuletzt | latest | |

## Tasks (S3)

The tasks lie in the Wabe; RustyMail reads and writes them through its socket (`crates/mail-tasks`).
Keys that go over the wire are the Wabe's own words and are never translated in code.

| German | English | Note |
|---|---|---|
| Aufgabe (in der Wabe) | `TaskView` (from `wabe-core`), task | `mail_assistant::Task` is something else: a to-do the assistant read out of a mail |
| Modul (Mail, Aufgaben) | `AppModule` (Mail / Tasks), `module_rail.rs` | the whole window switches; always `AppModule`, never bare `module`, that is a Rust module |
| Aufgabenliste | `TaskList` | on the wire `task_list` |
| Grundliste (eine je Bereich) | base list, `TaskList::is_base` | where a task without a list goes; the Wabe marks it (`base`), up to 0.14.0 it is the first one |
| Aufgabenansicht | `TasksView`, `tasks_view.rs` | |
| Stand aller Listen und Aufgaben | `TaskBoard`, `board.rs` | pure state, no input or output |
| Wabe | Wabe | a proper name, stays |
| Verbindung zur Wabe | `WabeLink`, `link.rs` | |
| was diese Wabe kann | `Capabilities` | read from `features` in its hello |
| Zustand der Aufgaben (Wabe fehlt, läuft nicht …) | `TaskState` | |
| Bereich der Wabe | `space` | not `area`: an `AccountArea` is mapped to a space |
| Bereich ohne Plattform (privat, geschäftlich) | `Purpose` (Private / Business) | which space a list belongs to; the word of the Wabe, and the only way a space is found |
| Bereichsumschalter, Bereichswahl | `area_switch.rs`, `AreaFilter` (All / Private / Business); Android and iOS: `AreaSwitch`, `AreaFilter` | one choice for mail and tasks, on the phones for the mail |
| Leiste (Mail, Aufgaben) | module rail, `module_rail.rs` | at the far left |
| angemeldet an der Wabe, Lesen und Schreiben | `TaskSession`, `session.rs` | one per space |
| Hintergrund-Faden für die Wabe | `TaskWorker`, `Request` (in), `Update` (out), `worker.rs` | the window never waits for the socket |
| Dringlichkeit, Aufschlüsselung | `urgency`, `breakdown` | the Wabe's words |
| Priorität dringend / hoch / mittel / niedrig | `urgent` / `high` / `medium` / `low` | keys of the Wabe |
| Status offen / in Arbeit / wartet / erledigt / abgebrochen | `open` / `in_progress` / `waiting` / `done` / `cancelled` | keys of the Wabe |
| abhaken | complete | sets `done`, never together with `status` |
| Ordnen nach Dringlichkeit / von Hand | `TaskOrder` (Urgency / Manual) | chosen per list, kept on the device |
| ziehen (Aufgabe, Liste) | reorder, `TaskChange::Reorder` / `TaskChange::ToList`, `task_drag.rs` | `drag.rs` files mail |
| Nachbar (beim Ziehen) | `Neighbour` (After / Before) | the Wabe finds the key for the place |
| Wabe einrichten, heben | set up, lift; `SetUp`, `Outcome`, `wabe_install.rs` | through the Wabe's own `install.sh` |
| eine andere Wabe (nicht von hier eingerichtet) | `Outcome::Foreign` | the installer's word, code 22; it is used, never touched |
| Beilage (die Wabe im Paket) | bundled Wabe | `/usr/lib/rustymail/wabe/` |

## Database (R5)

Migration `017_english_names.sql` renames every table, column, index and trigger of
`postfach.sqlite3` in one transaction. **Values stay byte for byte**: states (`offen`,
`beendet`), protocols, source kinds (`claude_abo`), the German serde keys in JSON columns
(`zugang_json` → `server_access_json` keeps `benutzer`, `anmeldeart` …), the names of
migrations in `migrations.name` (`001_grundgeruest` …), and the German comments that
001–016 wrote into their stored `CREATE` statements.

The search index `suche` (FTS5) cannot rename its columns or its `content=` table, so 017
drops it and builds `search` again from `search_text` (`'rebuild'`).

Words that came up for the names: `an` / `kopie` / `blindkopie` of a draft →
`to_addresses` / `cc_addresses` / `bcc_addresses` (`to` is an SQL keyword); `von` / `an` in
the search text → `sender` / `recipients` (`from` is one too); `aktuell` → `is_current`
(`current` is one too); `nachricht_id` (the local message id) → `local_id`, beside
`message_id` (the Message-ID header); `bezuege` → `message_references` (`references` is
an SQL keyword); `ausstehend` → `queue`.

| Table (German) | Table (English) | Columns German → English |
|---|---|---|
| `konten` | `accounts` | `beschriftung` → `label`, `adresse` → `address`, `protokoll` → `protocol`, `zugang_json` → `server_access_json`, `tresor_kennung` → `keyring_id`, `zuletzt_geprueft_am` → `last_checked_at`, `gesundheit` → `health`, `absendername` → `sender_name`, `signatur` → `signature`, `signatur_art` → `signature_kind`, `signatur_html` → `signature_html`, `formatiert` → `formatted` |
| `ordner` | `folders` | `konto_id` → `account_id`, `pfad` → `path`, `trenner` → `delimiter`, `rolle` → `role`, `gesamt` → `total`, `ungelesen` → `unread`, `abgeglichen_am` → `synced_at`, `server_anzahl` → `server_count`, `zustand` → `state`, `sortierung` → `sort_order`, `vollstaendig` → `complete` |
| `nachrichten` | `messages` | `konto_id` → `account_id`, `ordner_id` → `folder_id`, `server_kennung` → `server_id`, `thread_schluessel` → `thread_key`, `betreff` → `subject`, `von_name` → `from_name`, `von_adresse` → `from_address`, `gesendet_am` → `sent_at`, `empfangen_am` → `received_at`, `groesse` → `size`, `flaggen` → `flags`, `hat_anhang` → `has_attachment`, `koerper_geholt` → `body_fetched`, `gelesen` → `seen`, `markiert` → `flagged`, `betreff_normalisiert` → `subject_normalized`, `empfaenger` → `recipients`, `bezuege_bekannt` → `references_known`, `anhang_bekannt` → `attachment_checked` |
| `koerper` | `bodies` | `nachricht_id` → `local_id`, `roh` → `raw` |
| `anhaenge` | `attachments` | `nachricht_id` → `local_id`, `dateiname` → `filename`, `medientyp` → `media_type`, `groesse` → `size`, `pfad` → `path` |
| `ausstehend` | `queue` | `konto_id` → `account_id`, `art` → `kind`, `nutzlast_json` → `payload_json`, `angelegt_am` → `created_at`, `versuche` → `attempts`, `letzter_fehler` → `last_error` |
| `entwuerfe` | `drafts` | `konto_id` → `account_id`, `art` → `kind`, `bezug_nachricht_id` → `reference_id`, `bezug_offen` → `reference_pending`, `antwort_auf` → `in_reply_to`, `kette_json` → `chain_json`, `an` → `to_addresses`, `kopie` → `cc_addresses`, `blindkopie` → `bcc_addresses`, `betreff` → `subject`, `stand` → `version`, `aenderung` → `revision`, `hochgeladen` → `uploaded_revision`, `versuche` → `attempts`, `zustand` → `state`, `geaendert_am` → `changed_at`, `versand_message_id` → `submission_message_id`, `versand_am` → `submitted_at`, `mit_signatur` → `with_signature` |
| `entwurf_dateien` | `draft_files` | `entwurf_id` → `draft_id`, `stelle` → `position`, `dateiname` → `filename`, `medientyp` → `media_type`, `inhalt` → `content` |
| `entwurf_kopien` | `draft_copies` | `entwurf_id` → `draft_id`, `ordner_id` → `folder_id`, `eigene_message_id` → `own_message_id`, `kennung` → `remote_id`, `aktuell` → `is_current`, `gesehen` → `seen`, `versuche` → `attempts` |
| `schlummernd` | `snoozed` | `konto_id` → `account_id`, `thread_schluessel` → `thread_key`, `bis` → `until`, `schluesselwort` → `keyword`, `geweckt_am` → `woken_at` |
| `signatur_bilder` | `signature_images` | `konto_id` → `account_id`, `stelle` → `position`, `dateiname` → `filename`, `medientyp` → `media_type`, `inhalt` → `content` |
| `suchtext` | `search_text` | `zeile` → `id`, `nachricht_id` → `local_id`, `betreff` → `subject`, `von` → `sender`, `an` → `recipients` |
| `suche` | `search` | `betreff` → `subject`, `von` → `sender`, `an` → `recipients` |
| `bilderfreigaben` | `remote_content_permissions` | `absender` → `sender`, `seit` → `since` |
| `bezuege` | `message_references` | `nachricht_id` → `local_id` |
| `assistent` | `assistant` | `gewaehlt` → `selected` |
| `assistent_quellen` | `assistant_sources` | `kennung` → `id`, `art` → `kind`, `adresse` → `address`, `modell` → `model` |
| `assistent_konten` | `assistant_accounts` | `konto_id` → `account_id`, `seit` → `since` |
| `wanderungen` | `migrations` | `gelaufen_am` → `applied_at` |

| Index / trigger (German) | English |
|---|---|
| `nachrichten_thread` | `messages_thread` |
| `nachrichten_ordner_zeit` | `messages_folder_time` |
| `nachrichten_message_id` | `messages_message_id` |
| `nachrichten_ungelesen` | `messages_unread` |
| `nachrichten_betreff_norm` | `messages_subject_normalized` |
| `nachrichten_anhang_offen` | `messages_attachment_unchecked` |
| `entwuerfe_konto` | `drafts_account` |
| `entwurf_dateien_entwurf` | `draft_files_draft` |
| `entwurf_kopien_entwurf` | `draft_copies_draft` |
| `entwurf_kopien_ort` | `draft_copies_location` |
| `schlummernd_faellig` | `snoozed_due` |
| `bezuege_message_id` | `message_references_message_id` |
| `suchtext_zur_nachricht` | `search_text_to_message` |
| `suchtext_eingefuegt` | `search_text_inserted` |
| `suchtext_geloescht` | `search_text_deleted` |
| `suchtext_geaendert` | `search_text_updated` |

Files in the data directory, new in R5 (German like `postfach.sqlite3`, because they are
stored names beside it):

| Name | What |
|---|---|
| `postfach.sqlite3.vor-017` | copy of the database written with `VACUUM INTO` before 017 runs (backup) |
| `postfach.sqlite3.vor-017.geprueft` | marker: a later start found 017 done and the backup there; the backup and the marker go when the marker is older than 7 days |

| German | English |
|---|---|
| Sicherung | backup |
| Marke (Datei) | marker |
| Rückweg | rollback (way back) |

Where German SQL names stay in code: in `001`–`016`; in `Store::migrate`, which still
finds the list of migrations under `wanderungen` on a device before 017; and in tests
that build a device before 017 on purpose.

## Texts and languages (I1)

What a person reads comes from `crates/mail-texts`: one source (`texts/*.toml`, German and
English side by side), generated into Rust, Android `strings.xml` and the iOS String Catalog.

| German | English | Note |
|---|---|---|
| Übersetzung, Texte | texts | the crate is `mail-texts`, not `mail-i18n`: it holds the texts themselves |
| Texttabelle, Quelle | text source | the `texts/*.toml` files |
| Eintrag | entry | one key with `de` and `en` |
| Schlüssel (eines Eintrags) | key | snake_case, unique across all files |
| Sprache | Language | `Language::German` (default), `Language::English` |
| Sprache setzen | set_language | once at start, the app passes what its own resources chose |
| Sprachliste | preferred languages | the system's list; the first `de…`/`en…` wins, otherwise German |
| Platzhalter | placeholder | `{name}` for text, `{name:n}` for a number |
| Mehrzahl, Einzahl | plural (`other`), singular (`one`) | the only two forms German and English need |
| erzeugt | generated | files written by `TEXTS_WRITE=1 cargo test -p mail-texts` |
| Satz zu einem Fehler | error text | `core_error_text`, `assistant_error_text` |
| fester Nutzertext | fixed user text | a literal a person reads that is not in the text source |
| bleibt so (Ausnahme) | `i18n: keep` | line marker with a reason, e.g. a pattern that recognises foreign mail |
| bleibt so (Block) | `i18n: keep-start` … `i18n: keep-end` | comment lines around a list of such patterns; rustfmt moves end-of-line comments in lists |
| Antwortkopf | attribution | "Am … schrieb …:" / "On … wrote:", follows the app language |
| Weiterleitungskopf | forward header | "---------- Weitergeleitete Nachricht ----------", follows the app language; the core recognises both (`is_forward_header`) |
| Sprachwahl | language choice | desktop, Settings → Appearance: "Automatisch (System)" / "Deutsch" / "English" (`LanguageChoice`) |
| Datei `language` | `language` | in the data directory, holds `auto`, `de` or `en`; missing or unknown means `language_choice::DEFAULT`, which is German (decided 23.12.2026); "Automatisch (System)" is a choice, not the default |

## Tests

| German | English |
|---|---|
| Attrappe | Fake |
| nachgeahmt, Nachahmer | fake, FakeServer |
| Drehbuch | Script |
| Mitschrift | Transcript |
| Lauscher, Horcher | Listener |
| gegen Greenmail / Stalwart | against Greenmail / Stalwart |
| Testpost | test mail |

## Common verbs and adjectives

| German | English |
|---|---|
| holen / abrufen | fetch |
| lesen / schreiben | read / write |
| setzen / merken / sichern | set / save |
| vergessen | forget |
| löschen / entfernen | delete / remove |
| anlegen | create |
| nachtragen | fill_in |
| nachziehen | catch_up |
| aufräumen | clean_up |
| vormerken | schedule |
| übernehmen | adopt |
| zurücksetzen | reset |
| verschieben / kopieren / anhängen | move / copy / append |
| hochladen | upload |
| einordnen | file |
| wählen / auswählen | choose / select |
| beenden / abbrechen | finish / cancel |
| kappen | drop / truncate |
| kürzen | truncate |
| ausfegen | sweep |
| säubern / bereinigen | clean / sanitize |
| normalisieren | normalize |
| bestimmen | determine |
| höchstens / mindestens | at most (`max_…`) / at least (`min_…`) |
| Anzahl | count / limit |
| neu, neueste / alt, älteste | new, newest / old, oldest |
| offen / erledigt / gescheitert | pending / done / failed |
| flüchtig | ephemeral |
| vollständig | complete |
| formatiert | formatted |
| fremd / eigen | foreign / own |
| bekannt / unbekannt | known / unknown |
| gültig / ungültig | valid / invalid |
| unklar | unclear |
| erreichbar | reachable |
| unerwartet | unexpected |
