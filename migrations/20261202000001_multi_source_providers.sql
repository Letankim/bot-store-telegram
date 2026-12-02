-- =============================================================================
-- Multi-Server Provider Architecture:
-- - Server 1: Local / SMM plans (gemini_plans)
-- - Server 2: Internal Source API (api.altivoxai.com/api/v1, provider_code = 'altivox', default +70,000 VND)
-- - Server 3: Partner Shop API (telebot.aidesign.io.vn, provider_code = 'partner_v1')
-- Includes per-server visibility toggles, per-server profit markups, and auto vs manual fulfillment mode.
-- =============================================================================

-- 1. Extend app_settings with Server visibility/labels & Server 2 configuration
ALTER TABLE app_settings
    ADD COLUMN IF NOT EXISTS server1_visible BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN IF NOT EXISTS server1_label VARCHAR(64) NOT NULL DEFAULT 'Server 1',
    ADD COLUMN IF NOT EXISTS server2_visible BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN IF NOT EXISTS server2_label VARCHAR(64) NOT NULL DEFAULT 'Server 2',
    ADD COLUMN IF NOT EXISTS server3_visible BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN IF NOT EXISTS server3_label VARCHAR(64) NOT NULL DEFAULT 'Server 3',
    ADD COLUMN IF NOT EXISTS source2_base_url TEXT NOT NULL DEFAULT 'https://api.altivoxai.com/api/v1',
    ADD COLUMN IF NOT EXISTS source2_api_key TEXT NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS source2_enabled BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS source2_markup_vnd BIGINT NOT NULL DEFAULT 70000 CHECK (source2_markup_vnd >= 0),
    ADD COLUMN IF NOT EXISTS source2_sync_interval_secs INT NOT NULL DEFAULT 180 CHECK (source2_sync_interval_secs >= 30),
    ADD COLUMN IF NOT EXISTS source2_notify_changes BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN IF NOT EXISTS source2_order_mode VARCHAR(16) NOT NULL DEFAULT 'auto' CHECK (source2_order_mode IN ('auto', 'manual')),
    ADD COLUMN IF NOT EXISTS partner_shop_order_mode VARCHAR(16) NOT NULL DEFAULT 'auto' CHECK (partner_shop_order_mode IN ('auto', 'manual'));

-- 2. Extend partner_products to isolate products cleanly by provider_code + external_key
ALTER TABLE partner_products
    ADD COLUMN IF NOT EXISTS provider_code VARCHAR(32) NOT NULL DEFAULT 'partner_v1',
    ADD COLUMN IF NOT EXISTS external_key VARCHAR(128) NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS category_id VARCHAR(128),
    ADD COLUMN IF NOT EXISTS product_position INT NOT NULL DEFAULT 0,
    ADD COLUMN IF NOT EXISTS delivery_mode VARCHAR(32) NOT NULL DEFAULT 'auto_stock',
    ADD COLUMN IF NOT EXISTS is_upgrade_account BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS requires_customer_email BOOLEAN NOT NULL DEFAULT FALSE;

UPDATE partner_products
SET external_key = external_id::text
WHERE external_key = '';

ALTER TABLE partner_products
    DROP CONSTRAINT IF EXISTS partner_products_external_id_key;

ALTER TABLE partner_products
    ALTER COLUMN external_id SET DEFAULT 0;

CREATE UNIQUE INDEX IF NOT EXISTS uq_partner_products_provider_key
    ON partner_products(provider_code, external_key);

CREATE INDEX IF NOT EXISTS idx_partner_products_provider_cat
    ON partner_products(provider_code, is_active, category_sort ASC, product_position ASC);

-- 3. Extend partner_orders to track provider_code, string product key, customer email & manual PENDING status
ALTER TABLE partner_orders
    ADD COLUMN IF NOT EXISTS provider_code VARCHAR(32) NOT NULL DEFAULT 'partner_v1',
    ADD COLUMN IF NOT EXISTS external_product_key VARCHAR(128) NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS upstream_order_code VARCHAR(64),
    ADD COLUMN IF NOT EXISTS customer_email VARCHAR(255);

UPDATE partner_orders
SET external_product_key = external_product_id::text
WHERE external_product_key = '';

ALTER TABLE partner_orders
    DROP CONSTRAINT IF EXISTS partner_orders_status_check;

ALTER TABLE partner_orders
    ADD CONSTRAINT partner_orders_status_check
    CHECK (status IN ('PENDING', 'PROCESSING', 'COMPLETED', 'REFUNDED'));
