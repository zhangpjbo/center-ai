CREATE TABLE assets (
    id UUID PRIMARY KEY,
    owner_id UUID NOT NULL REFERENCES users(id),
    shared BOOLEAN NOT NULL DEFAULT FALSE,
    name TEXT NOT NULL,
    content_type TEXT NOT NULL,
    bytes BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
ALTER TABLE redemption_codes ADD COLUMN revoked_at TIMESTAMPTZ;
CREATE TABLE daily_stats (
    day DATE NOT NULL,
    user_id UUID NOT NULL REFERENCES users(id),
    model TEXT NOT NULL,
    requests BIGINT NOT NULL,
    succeeded BIGINT NOT NULL,
    billed_micros BIGINT NOT NULL,
    cost_micros BIGINT NOT NULL,
    PRIMARY KEY(day,user_id,model)
);
CREATE TABLE notification_events (
    id UUID PRIMARY KEY,
    user_id UUID REFERENCES users(id),
    kind TEXT NOT NULL,
    body TEXT NOT NULL,
    delivery TEXT NOT NULL DEFAULT 'in_app',
    seen_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
