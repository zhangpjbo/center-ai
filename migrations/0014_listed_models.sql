CREATE VIEW listed_models AS
SELECT * FROM models WHERE enabled AND NOT (config @> '{"listed":false}'::jsonb);
