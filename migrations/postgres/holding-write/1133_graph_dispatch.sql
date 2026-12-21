ALTER TABLE outbox_events
    ADD COLUMN graph_claim_token TEXT CHECK (graph_claim_token IS NULL OR char_length(graph_claim_token) BETWEEN 1 AND 200),
    ADD COLUMN graph_claim_until BIGINT CHECK (graph_claim_until IS NULL OR graph_claim_until > 0),
    ADD COLUMN graph_claim_fence BIGINT NOT NULL DEFAULT 0 CHECK (graph_claim_fence >= 0 AND graph_claim_fence <= 9007199254740991),
    ADD COLUMN graph_uncertain_at BIGINT CHECK (graph_uncertain_at IS NULL OR graph_uncertain_at > 0);
ALTER TABLE outbox_events
    ADD CONSTRAINT graph_dispatch_claim_shape CHECK ((graph_claim_token IS NULL) = (graph_claim_until IS NULL)),
    ADD CONSTRAINT graph_dispatch_uncertain_shape CHECK (graph_uncertain_at IS NULL OR graph_claim_token IS NOT NULL),
    ADD CONSTRAINT graph_dispatch_published_shape CHECK (published_at IS NULL OR (graph_claim_token IS NULL AND graph_claim_until IS NULL AND graph_uncertain_at IS NULL));
CREATE INDEX graph_dispatch_claimed_idx ON outbox_events (graph_claim_until)
    WHERE graph_claim_token IS NOT NULL AND published_at IS NULL;
