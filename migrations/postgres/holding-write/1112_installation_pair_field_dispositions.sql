ALTER TABLE installation_pair_field_sharing
    ADD COLUMN disposition TEXT CHECK (disposition IN ('locked', 'ranged', 'delegated')),
    ADD COLUMN range_min BIGINT,
    ADD COLUMN range_max BIGINT,
    ADD COLUMN can_read BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN can_write BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN can_export BOOLEAN NOT NULL DEFAULT FALSE,
    ADD CONSTRAINT installation_pair_field_sharing_disposition_check CHECK (
        (disposition IS NULL AND range_min IS NULL AND range_max IS NULL)
        OR (disposition = 'locked' AND range_min IS NULL AND range_max IS NULL)
        OR (disposition IN ('ranged', 'delegated')
            AND range_min IS NOT NULL AND range_max IS NOT NULL AND range_min <= range_max)
    );
