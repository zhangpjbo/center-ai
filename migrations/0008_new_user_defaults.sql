-- Match prototype defaults for newly created users only. Existing preferences
-- and explicitly configured site defaults remain unchanged.
ALTER TABLE users ALTER COLUMN concurrency SET DEFAULT 6;
ALTER TABLE users ALTER COLUMN notify_below_micros SET DEFAULT 5000000;

UPDATE settings
SET value = '{"default_concurrency":6,"default_notify_below_micros":5000000}'::jsonb || value,
    updated_at = now()
WHERE key = 'site';
