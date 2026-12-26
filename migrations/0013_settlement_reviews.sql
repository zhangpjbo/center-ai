ALTER TABLE requests ADD COLUMN review_reason TEXT GENERATED ALWAYS AS (
    CASE WHEN status = 'uncertain' THEN CASE
        WHEN jsonb_typeof(metadata->'unbilled_micros') = 'number'
            AND metadata->'unbilled_micros' > '0'::jsonb THEN 'reservation_exceeded'
        WHEN usage ? 'pricing_error' THEN 'unpriceable_usage'
        WHEN error_code IS NOT NULL THEN error_code
        WHEN usage->>'source' IN ('undelivered', 'delivered_estimate', 'reservation_estimate', 'recovery_reservation_estimate')
            THEN 'missing_or_invalid_final_usage'
        ELSE 'insufficient_evidence'
    END END
) STORED;

CREATE INDEX requests_settlement_review_idx ON requests (created_at DESC, id DESC) WHERE status = 'uncertain';

CREATE TABLE settlement_reviews (
    request_id UUID PRIMARY KEY REFERENCES requests(id),
    actor_id UUID NOT NULL REFERENCES users(id),
    action TEXT NOT NULL CHECK (action = 'confirm_estimate'),
    note TEXT NOT NULL CHECK (octet_length(note) BETWEEN 1 AND 1000 AND btrim(note) <> ''),
    reviewed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    evidence JSONB NOT NULL CHECK (jsonb_typeof(evidence) = 'object')
);

CREATE FUNCTION reject_settlement_review_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'settlement reviews are append-only' USING ERRCODE = '23514';
END;
$$;

CREATE TRIGGER settlement_reviews_immutable BEFORE UPDATE OR DELETE OR TRUNCATE ON settlement_reviews
FOR EACH STATEMENT EXECUTE FUNCTION reject_settlement_review_change();
