-- Per-product purchase form configuration for Server 2 & Server 3 (`partner_products`)
-- + AES-256-GCM encrypted customer input column on `partner_orders`

ALTER TABLE partner_products
    ADD COLUMN IF NOT EXISTS form_mode VARCHAR(32) NOT NULL DEFAULT 'none'
        CHECK (form_mode IN ('none', 'email_only', 'mail_pass_2fa', 'custom_note')),
    ADD COLUMN IF NOT EXISTS custom_field_label TEXT NOT NULL DEFAULT '';

UPDATE partner_products
SET form_mode = 'email_only'
WHERE (requires_customer_email = TRUE OR delivery_mode = 'add_mail')
  AND form_mode = 'none';

ALTER TABLE partner_orders
    ADD COLUMN IF NOT EXISTS customer_input_encrypted BYTEA,
    ADD COLUMN IF NOT EXISTS customer_input_nonce BYTEA;
