-- Version 18: unread mail that only the server has (#11674).
--
-- The number at a folder counted what is on this device. Older unread mail
-- was missing from it, and fetching older headers made it grow although
-- nothing had arrived.
--
-- `unread_at_server`: how many unread mails of the folder are at the server
-- but not on this device: the server's number (IMAP STATUS UNSEEN, JMAP
-- unreadEmails) minus the unread ones here, taken when a sync asked. Shown is
-- this plus the unread ones here. So the number falls at once when something
-- is read, without network too, and stays the same when an older mail comes
-- onto the device and changes sides.
--
-- 0 until the server was asked: then only what is here counts, as before.
--
-- Not to be confused with `unread` (from 001, never filled).

ALTER TABLE folders ADD COLUMN unread_at_server INTEGER NOT NULL DEFAULT 0;
