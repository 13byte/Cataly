-- Keep retry decisions across a crash without changing any existing state or constraint.
ALTER TABLE outbox_parts ADD COLUMN retry_done INTEGER NOT NULL DEFAULT 0;
ALTER TABLE outbox_parts ADD COLUMN attempted_ms INTEGER;
ALTER TABLE event_deliveries ADD COLUMN retry_done INTEGER NOT NULL DEFAULT 0;
ALTER TABLE event_deliveries ADD COLUMN attempted_ms INTEGER;
CREATE INDEX event_deliveries_retry ON event_deliveries (event_id, destination)
    WHERE state = 'uncertain' AND retry_done = 0;
