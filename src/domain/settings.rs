use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct AppSettings {
    pub id: i16,
    pub support_handle: String,
    pub min_deposit_vnd: i64,
    pub referral_reward_vnd: i64,
    pub referred_bonus_vnd: i64,
    pub referral_min_first_deposit_vnd: i64,
    pub quick_deposit_amounts: String,
    pub smm_api_base_url: String,
    pub smm_api_key: String,
    pub smm_auto_push: bool,
    pub smm_default_mode: String,
    pub smm_auto_refund_on_fail: bool,
    pub partner_shop_base_url: String,
    pub partner_shop_api_key: String,
    pub partner_shop_enabled: bool,
    pub partner_shop_markup_vnd: i64,
    pub partner_shop_sync_interval_secs: i32,
    pub partner_shop_notify_changes: bool,
    pub partner_shop_order_mode: String,
    pub auto_sync_worker_url: String,
    pub telethon_auto_sync: bool,
    pub server1_visible: bool,
    pub server1_label: String,
    pub server2_visible: bool,
    pub server2_label: String,
    pub server3_visible: bool,
    pub server3_label: String,
    pub source2_base_url: String,
    pub source2_api_key: String,
    pub source2_enabled: bool,
    pub source2_markup_vnd: i64,
    pub source2_sync_interval_secs: i32,
    pub source2_notify_changes: bool,
    pub source2_order_mode: String,
    pub default_delivery_template: String,
    pub default_delivery_info_note: String,
    pub default_delivery_image_url: String,
    pub updated_at: DateTime<Utc>,
}

impl AppSettings {
    /// Parse comma-separated quick deposit amounts (e.g. `"40000,80000,150000,300000"`).
    pub fn parsed_quick_amounts(&self) -> Vec<i64> {
        let parsed: Vec<i64> = self
            .quick_deposit_amounts
            .split(',')
            .filter_map(|s| s.trim().parse::<i64>().ok())
            .filter(|&v| v >= self.min_deposit_vnd)
            .collect();

        if parsed.is_empty() {
            vec![
                self.min_deposit_vnd.max(40_000),
                self.min_deposit_vnd.max(80_000),
                self.min_deposit_vnd.max(150_000),
                self.min_deposit_vnd.max(300_000),
            ]
        } else {
            parsed
        }
    }
}
