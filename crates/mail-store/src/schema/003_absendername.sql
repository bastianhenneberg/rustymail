-- Fassung 3: der Name, der im „Von" ausgehender Mails steht.
--
-- Bisher stand dort die Beschriftung des Kontos. Die ist aber ein Name für
-- einen selbst („Arbeit", „Testkonto Stalwart") und hat in der Mail an einen
-- Kunden nichts verloren. Leer heisst: nur die Adresse.
--
-- Eigene Datei statt Änderung an 001 — siehe dort.

ALTER TABLE konten ADD COLUMN absendername TEXT;
