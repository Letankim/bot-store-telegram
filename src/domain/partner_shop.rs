use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct PartnerProduct {
    pub id: Uuid,
    pub provider_code: String,
    pub external_id: i64,
    pub external_key: String,
    pub name: String,
    pub description: String,
    pub product_type: String,
    pub emoji: String,
    pub image_url: Option<String>,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    pub category_emoji: Option<String>,
    pub category_sort: i32,
    pub product_position: i32,
    pub delivery_mode: String,
    pub is_upgrade_account: bool,
    pub requires_customer_email: bool,
    pub form_mode: String,
    pub form_timing: String,
    pub custom_field_label: String,
    pub delivery_template: String,
    pub delivery_info_note: String,
    pub delivery_image_url: String,
    pub partner_price_vnd: i64,
    pub custom_markup_vnd: Option<i64>,
    pub sell_price_vnd: i64,
    pub stock: i32,
    pub sold_count: i32,
    pub is_manual: bool,
    pub is_active: bool,
    pub is_maintenance: bool,
    pub maintenance_note: String,
    pub last_synced_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Customer-safe view of a synced Partner Shop product (never exposes partner cost, profit margin, or upstream brand names).
#[derive(Debug, Clone, Serialize)]
pub struct PublicPartnerProduct {
    pub id: Uuid,
    pub provider_code: String,
    pub server_number: u8,
    pub name: String,
    pub description: String,
    pub product_type: String,
    pub emoji: String,
    pub image_url: Option<String>,
    pub category_name: Option<String>,
    pub category_emoji: Option<String>,
    pub delivery_mode: String,
    pub requires_customer_email: bool,
    pub form_mode: String,
    pub form_timing: String,
    pub custom_field_label: String,
    pub sell_price_vnd: i64,
    pub stock: i32,
    pub sold_count: i32,
    pub is_maintenance: bool,
    pub maintenance_note: String,
}

impl From<PartnerProduct> for PublicPartnerProduct {
    fn from(p: PartnerProduct) -> Self {
        let is_s2 = p.provider_code == "altivox";
        let needs_email = p.form_mode == "email_only";
        Self {
            id: p.id,
            provider_code: if is_s2 {
                "server_2".to_string()
            } else {
                "server_3".to_string()
            },
            server_number: if is_s2 { 2 } else { 3 },
            name: p.name,
            description: p.description,
            product_type: p.product_type,
            emoji: p.emoji,
            image_url: p.image_url,
            category_name: p.category_name,
            category_emoji: p.category_emoji,
            delivery_mode: p.delivery_mode,
            requires_customer_email: needs_email,
            form_mode: p.form_mode,
            form_timing: p.form_timing,
            custom_field_label: p.custom_field_label,
            sell_price_vnd: p.sell_price_vnd,
            stock: p.stock,
            sold_count: p.sold_count,
            is_maintenance: p.is_maintenance,
            maintenance_note: p.maintenance_note,
        }
    }
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct PartnerOrder {
    pub id: Uuid,
    pub order_code: String,
    pub user_id: Uuid,
    pub partner_product_id: Uuid,
    pub provider_code: String,
    pub external_product_id: i64,
    pub external_product_key: String,
    pub upstream_order_code: Option<String>,
    pub customer_email: Option<String>,
    #[serde(skip_serializing)]
    pub customer_input_encrypted: Option<Vec<u8>>,
    #[serde(skip_serializing)]
    pub customer_input_nonce: Option<Vec<u8>>,
    pub product_name: String,
    pub quantity: i32,
    pub unit_partner_price_vnd: i64,
    pub unit_sell_price_vnd: i64,
    pub total_partner_cost_vnd: i64,
    pub total_sell_price_vnd: i64,
    pub profit_vnd: i64,
    #[serde(skip_serializing)]
    pub items_encrypted: Option<Vec<u8>>,
    #[serde(skip_serializing)]
    pub nonce: Option<Vec<u8>>,
    pub status: String,
    pub awaiting_customer_input: bool,
    pub input_request_mode: String,
    pub input_request_fields: String,
    pub input_request_note: String,
    pub input_request_required: bool,
    pub delivery_image_url: String,
    pub error_note: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_public_partner_product_maps_manual_altivox_to_server2() {
        let now = Utc::now();
        let prod = PartnerProduct {
            id: Uuid::new_v4(),
            provider_code: "altivox".to_string(),
            external_id: 0,
            external_key: "manual_abc123".to_string(),
            name: "Gói Custom Server 2".to_string(),
            description: "Mô tả gói".to_string(),
            product_type: "account".to_string(),
            emoji: "💎".to_string(),
            image_url: None,
            category_id: None,
            category_name: Some("GEMINI PRO".to_string()),
            category_emoji: Some("✨".to_string()),
            category_sort: 0,
            product_position: 0,
            delivery_mode: "manual".to_string(),
            is_upgrade_account: false,
            requires_customer_email: false,
            form_mode: "mail_pass_2fa".to_string(),
            form_timing: "after_buy".to_string(),
            custom_field_label: "Nhập Mail|Pass|2FA".to_string(),
            delivery_template: String::new(),
            delivery_info_note: String::new(),
            delivery_image_url: String::new(),
            partner_price_vnd: 50_000,
            custom_markup_vnd: Some(70_000),
            sell_price_vnd: 120_000,
            stock: 25,
            sold_count: 0,
            is_manual: true,
            is_active: true,
            is_maintenance: false,
            maintenance_note: "Vui lòng thử lại sau.".to_string(),
            last_synced_at: now,
            created_at: now,
            updated_at: now,
        };

        let public = PublicPartnerProduct::from(prod);
        assert_eq!(public.server_number, 2);
        assert_eq!(public.provider_code, "server_2");
        assert_eq!(public.form_mode, "mail_pass_2fa");
        assert_eq!(public.form_timing, "after_buy");
        assert_eq!(public.sell_price_vnd, 120_000);
        assert!(!public.requires_customer_email);
    }
}
