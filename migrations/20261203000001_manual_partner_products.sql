-- Support manually created products inside Server 2 (`altivox`) & Server 3 (`partner_v1`).
-- Manual products bypass auto-sync stock-zeroing & global markup recalculation,
-- and are always fulfilled manually via PENDING -> Admin completion flow.

ALTER TABLE partner_products
    ADD COLUMN IF NOT EXISTS is_manual BOOLEAN NOT NULL DEFAULT FALSE;
