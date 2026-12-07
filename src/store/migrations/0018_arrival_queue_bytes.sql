-- Schema v18 (additive): both arrival admission checks sum the queued bytes of one relay.
-- Cover that sum without looking up payload-bearing table rows.
CREATE INDEX arrival_queue_relay_bytes ON arrival_queue (relay, bytes);
