-- Version 19: the area an account belongs to (#12062).
--
-- One field per account, not a type beside an area: two fields could
-- contradict each other. Whether something is private is a property of the
-- area. The core hands it out so that a task made from a mail can suggest the
-- area of the account the mail came to.
--
-- `area` is a key of RustyMail: 'private' or 'business'. It is NOT the name of
-- a space of the Wabe. The Wabe has one space today (`local`), so both values
-- would be the same, and that name changes when the device is paired. Which
-- space a key stands for will be kept in one place, not in every account.
--
-- No CHECK, as in 016: SQLite can only change a CHECK list by rebuilding the
-- table, and more areas are to come. A key the core does not know (a database
-- of a newer version) is read as private and stays as it is.
--
-- Every account that is there already is private.

ALTER TABLE accounts ADD COLUMN area TEXT NOT NULL DEFAULT 'private';
