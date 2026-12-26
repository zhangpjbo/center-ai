CREATE TABLE wallet_topup_batches (
    operation_id UUID PRIMARY KEY,
    actor_id UUID NOT NULL REFERENCES users(id),
    amount_micros BIGINT NOT NULL CHECK (amount_micros > 0),
    note TEXT NOT NULL CHECK (octet_length(note) BETWEEN 1 AND 1000),
    recipient_count BIGINT NOT NULL CHECK (recipient_count > 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

ALTER TABLE ledger ADD COLUMN topup_batch_id UUID REFERENCES wallet_topup_batches(operation_id);
CREATE UNIQUE INDEX ledger_topup_batch_user_idx ON ledger (topup_batch_id, user_id)
    WHERE topup_batch_id IS NOT NULL;
