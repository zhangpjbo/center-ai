CREATE TABLE error_events (
    id BIGSERIAL PRIMARY KEY,
    request_id UUID NOT NULL REFERENCES requests(id),
    status_code INTEGER NOT NULL,
    rule_id UUID REFERENCES rules(id) ON DELETE SET NULL,
    rule_name TEXT,
    original_redacted TEXT,
    client_text TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX error_events_time_idx ON error_events(created_at DESC);
CREATE INDEX notifications_owner_time_idx ON notification_events(user_id,created_at DESC);

-- Repair earlier multiple pins before enforcing a single site-wide pin.
WITH ranked AS (SELECT id,row_number() OVER(ORDER BY updated_at DESC,id) AS position FROM announcements WHERE pinned)
UPDATE announcements SET pinned=false WHERE id IN(SELECT id FROM ranked WHERE position>1);
CREATE UNIQUE INDEX announcements_single_pin ON announcements(pinned) WHERE pinned;
