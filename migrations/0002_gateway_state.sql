ALTER TABLE api_keys ADD COLUMN revoked_at TIMESTAMPTZ;

CREATE TABLE upstream_responses (
    response_id TEXT PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users(id),
    api_key_id UUID REFERENCES api_keys(id),
    channel_id UUID NOT NULL REFERENCES channels(id),
    channel_key_id UUID NOT NULL REFERENCES channel_keys(id),
    model TEXT NOT NULL,
    request_id UUID NOT NULL REFERENCES requests(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX upstream_responses_owner_idx ON upstream_responses(user_id,created_at);

CREATE TABLE sticky_routes (
    session_hash TEXT PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users(id),
    channel_id UUID NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    channel_key_id UUID NOT NULL REFERENCES channel_keys(id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL
);

ALTER TABLE request_attempts ADD COLUMN reserved_cost_micros BIGINT NOT NULL DEFAULT 0 CHECK(reserved_cost_micros>=0);
ALTER TABLE request_attempts ADD COLUMN cost_micros BIGINT NOT NULL DEFAULT 0 CHECK(cost_micros>=0);
ALTER TABLE request_attempts ADD COLUMN finished_at TIMESTAMPTZ;

