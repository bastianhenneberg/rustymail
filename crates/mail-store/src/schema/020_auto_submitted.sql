-- Version 20: whether a program sent the mail (#12120).
--
-- `messages.auto_submitted`: the keyword of the header field Auto-Submitted
-- (RFC 3834), lowercase, without parameters. An out-of-office notice says
-- 'auto-replied', a system mail 'auto-generated'. Text and not yes or no, so
-- that the two can be told apart.
--   NULL  its headers were never read for it: everything from before this
--         version, until a sync fills it in
--   'no'  no such field, or it says so itself
--
-- `messages.received_at` has been there since version 1 and was never written.
-- From this version on the sync writes it together with `auto_submitted`, and
-- what is NULL there as well is filled in by the same question.
--
-- The partial index keeps the question "is anything still missing?" after
-- every sync cheap: if nothing is, it is empty. As in 015.

ALTER TABLE messages ADD COLUMN auto_submitted TEXT;

CREATE INDEX messages_auto_submitted_open ON messages (folder_id, sent_at DESC)
    WHERE auto_submitted IS NULL;
