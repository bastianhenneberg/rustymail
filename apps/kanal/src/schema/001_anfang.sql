-- Was der Dienst nach einem Absturz noch wissen muss. Eigene Datenbank: Die
-- der App (mail-store) bleibt davon unberührt.

CREATE TABLE konten (
    konto_id       TEXT PRIMARY KEY,
    -- Wie das Konto bei nanohive heißt.
    name           TEXT NOT NULL UNIQUE,
    adresse        TEXT NOT NULL,
    an             INTEGER NOT NULL DEFAULT 0,
    -- Zählt jedes Einschalten. Wer mit einer älteren Nummer schreiben will,
    -- arbeitet mit einem Stand, der nicht mehr gilt.
    einschaltung   INTEGER NOT NULL DEFAULT 0,
    seit           INTEGER,
    aus_grund      TEXT,
    -- Die Kennung der eigenen Marke beim Server. Leer: Er kann keine.
    marke          TEXT,
    empfangsserver TEXT,
    -- Was nanohive zuletzt über das Konto gesagt wurde.
    stand          TEXT,
    stand_grund    TEXT,
    stand_am       INTEGER
);

-- mail_core::eingang::Eingangsstelle, auf drei Tabellen verteilt.
CREATE TABLE stellen (
    konto_id TEXT PRIMARY KEY,
    pfad     TEXT NOT NULL,
    bestand  INTEGER,
    marke    TEXT
);
CREATE TABLE offene (
    nr       INTEGER PRIMARY KEY AUTOINCREMENT,
    konto_id TEXT NOT NULL,
    kennung  TEXT NOT NULL,
    merkmal  TEXT NOT NULL,
    UNIQUE (konto_id, kennung)
);
CREATE TABLE bekannte (
    konto_id TEXT NOT NULL,
    kennung  TEXT NOT NULL,
    merkmal  TEXT NOT NULL,
    PRIMARY KEY (konto_id, kennung)
) WITHOUT ROWID;

-- Je übergebener Mail: wozu sie gehört und wohin eine Antwort ginge. Steht
-- hier, BEVOR nanohive sie bekommt.
CREATE TABLE mails (
    konto_id   TEXT NOT NULL,
    id         TEXT NOT NULL,
    am         INTEGER NOT NULL,
    gespraech  TEXT NOT NULL,
    message_id TEXT,
    -- Nur, wenn der eigene Server den Absender bewiesen hat.
    absender   TEXT,
    antwort    TEXT,
    uebergeben INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (konto_id, id)
) WITHOUT ROWID;
CREATE INDEX mails_nach_message_id ON mails (konto_id, message_id);
CREATE INDEX mails_nach_gespraech ON mails (konto_id, gespraech);

-- Mails, die nanohive nie bekommt. Ein Mensch findet sie in `status`.
CREATE TABLE beiseite (
    nr       INTEGER PRIMARY KEY AUTOINCREMENT,
    konto_id TEXT NOT NULL,
    id       TEXT,
    am       INTEGER NOT NULL,
    betreff  TEXT,
    grund    TEXT NOT NULL
);

CREATE TABLE dienst (
    schluessel TEXT PRIMARY KEY,
    wert       TEXT NOT NULL
);
