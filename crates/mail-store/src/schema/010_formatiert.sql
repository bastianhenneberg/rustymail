-- Formatiert schreiben (#11452).
--
-- Ein Entwurf trägt sein Dokument als HTML — dieselbe Form, die auch beim
-- Server liegt, damit es einen Leser für beide Wege gibt. NULL heißt
-- „Nur Text“: Dann gilt `text` wie bisher. Alte Entwürfe sind Klartext und
-- bleiben es.
ALTER TABLE entwuerfe ADD COLUMN html TEXT;

-- Bilder im Text eines Entwurfs liegen neben seinen Anhängen, mit der
-- Content-ID, unter der das HTML sie nennt. NULL heißt: ein Anhang.
ALTER TABLE entwurf_dateien ADD COLUMN content_id TEXT;

-- Wie neue Mails dieses Kontos beginnen: formatiert (1) oder als Klartext (0).
ALTER TABLE konten ADD COLUMN formatiert INTEGER NOT NULL DEFAULT 1;
