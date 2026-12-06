-- A restart continuation is armed only after the original reply is posted. Its inbox
-- admission is committed with inbox_id; its result has its own stable relay outbox key.
-- reminders counts the stop gate's reminders to post that result.
CREATE TABLE restart_follow_ups (
    relay      TEXT NOT NULL,
    room       TEXT NOT NULL,
    message    TEXT NOT NULL,
    prompt     TEXT NOT NULL,
    armed_ms   INTEGER NOT NULL,
    inbox_id   INTEGER,
    reminders  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (relay, room, message),
    FOREIGN KEY (relay, room, message) REFERENCES handoffs (relay, room, message) ON DELETE CASCADE
) STRICT;
