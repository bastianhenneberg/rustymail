-- Von einem anderen Gerät übernommen: Vor `ab` geht nichts hinaus. Dann ist
-- nachzuholen, was die Marken in `erbt` (Kennungen, mit Komma) offen ließen.
-- `erbt` leer, aber nicht NULL: Es gab ein Gerät, seine Kennung taugt nicht.
ALTER TABLE konten ADD COLUMN ab INTEGER;
ALTER TABLE konten ADD COLUMN erbt TEXT;
ALTER TABLE konten ADD COLUMN vorgeraet TEXT;
-- Wie das Übernehmen ausging, für `status`.
ALTER TABLE konten ADD COLUMN hinweis TEXT;

-- Für diese Mail ging schon eine Anfrage an nanohive hinaus, und eine Zusage
-- fehlt. Stirbt der Dienst hier, weiß niemand, ob nanohive sie hat.
ALTER TABLE offene ADD COLUMN unterwegs INTEGER NOT NULL DEFAULT 0;
