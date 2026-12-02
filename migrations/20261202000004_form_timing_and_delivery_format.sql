-- Form timing (before_buy vs after_buy) + Configurable Delivery Format (Messages & Images)
-- + Persistent PostgreSQL media storage for uploaded delivery images

ALTER TABLE app_settings
    ADD COLUMN IF NOT EXISTS default_delivery_template TEXT NOT NULL DEFAULT E'✅ Đơn #{order_code} đã xong\n📦 {product_name}\n\n{items}',
    ADD COLUMN IF NOT EXISTS default_delivery_info_note TEXT NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS default_delivery_image_url TEXT NOT NULL DEFAULT '';

ALTER TABLE gemini_plans
    ADD COLUMN IF NOT EXISTS form_timing VARCHAR(32) NOT NULL DEFAULT 'before_buy'
        CHECK (form_timing IN ('before_buy', 'after_buy')),
    ADD COLUMN IF NOT EXISTS delivery_template TEXT NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS delivery_info_note TEXT NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS delivery_image_url TEXT NOT NULL DEFAULT '';

ALTER TABLE partner_products
    ADD COLUMN IF NOT EXISTS form_timing VARCHAR(32) NOT NULL DEFAULT 'before_buy'
        CHECK (form_timing IN ('before_buy', 'after_buy')),
    ADD COLUMN IF NOT EXISTS delivery_template TEXT NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS delivery_info_note TEXT NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS delivery_image_url TEXT NOT NULL DEFAULT '';

ALTER TABLE activation_orders
    ADD COLUMN IF NOT EXISTS awaiting_customer_input BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS delivery_image_url TEXT NOT NULL DEFAULT '';

ALTER TABLE partner_orders
    ADD COLUMN IF NOT EXISTS awaiting_customer_input BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS delivery_image_url TEXT NOT NULL DEFAULT '';

CREATE TABLE IF NOT EXISTS media_assets (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    mime_type VARCHAR(64) NOT NULL,
    file_name VARCHAR(255) NOT NULL DEFAULT '',
    data BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
