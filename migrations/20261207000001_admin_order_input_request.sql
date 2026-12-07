-- Admin-triggered mandatory customer info requests per order (Server 1 & Server 2/3)
-- Allows Admin to request selectable fields (email, password, authenticator, backup_codes, custom_note)
-- on any non-refunded order and forces a blocking prompt when the customer logs into the Web Storefront.

ALTER TABLE activation_orders
    ADD COLUMN IF NOT EXISTS input_request_mode VARCHAR(32) NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS input_request_fields TEXT NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS input_request_note TEXT NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS input_request_required BOOLEAN NOT NULL DEFAULT FALSE;

ALTER TABLE partner_orders
    ADD COLUMN IF NOT EXISTS input_request_mode VARCHAR(32) NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS input_request_fields TEXT NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS input_request_note TEXT NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS input_request_required BOOLEAN NOT NULL DEFAULT FALSE;
