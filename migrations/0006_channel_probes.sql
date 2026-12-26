CREATE TABLE channel_probes (
    id BIGSERIAL PRIMARY KEY,
    channel_id UUID NOT NULL REFERENCES channels(id),
    ok BOOLEAN NOT NULL,
    elapsed_ms INTEGER NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX channel_probes_time_idx ON channel_probes(channel_id,created_at DESC);
