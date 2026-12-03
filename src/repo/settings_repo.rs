use sqlx::PgPool;

use crate::{domain::settings::AppSettings, error::AppError};

pub async fn get_settings(pool: &PgPool) -> Result<AppSettings, AppError> {
    let row = sqlx::query_as::<_, AppSettings>("SELECT * FROM app_settings WHERE id = 1")
        .fetch_one(pool)
        .await?;
    Ok(row)
}

#[allow(clippy::too_many_arguments)]
pub async fn update_settings(
    pool: &PgPool,
    support_handle: &str,
    min_deposit_vnd: i64,
    referral_reward_vnd: i64,
    referred_bonus_vnd: i64,
    referral_min_first_deposit_vnd: i64,
    quick_deposit_amounts: &str,
    smm_api_base_url: Option<&str>,
    smm_api_key: Option<&str>,
    smm_auto_push: Option<bool>,
    smm_default_mode: Option<&str>,
    smm_auto_refund_on_fail: Option<bool>,
) -> Result<AppSettings, AppError> {
    if min_deposit_vnd < 1_000 {
        return Err(AppError::Validation(
            "Số tiền nạp tối thiểu phải từ 1.000 đ trở lên.".to_string(),
        ));
    }
    if referral_reward_vnd < 0 || referred_bonus_vnd < 0 || referral_min_first_deposit_vnd < 0 {
        return Err(AppError::Validation(
            "Giá trị thưởng và điều kiện nạp lần đầu không được âm.".to_string(),
        ));
    }

    let handle_clean = support_handle.trim();
    if handle_clean.is_empty() {
        return Err(AppError::Validation(
            "Tài khoản hỗ trợ không được để trống.".to_string(),
        ));
    }

    if let Some(mode) = smm_default_mode {
        if !matches!(mode, "autopay" | "payadd" | "extract") {
            return Err(AppError::Validation(
                "Chế độ API chỉ hỗ trợ: autopay, payadd, hoặc extract.".to_string(),
            ));
        }
    }

    let updated = sqlx::query_as::<_, AppSettings>(
        "UPDATE app_settings
         SET support_handle = $1,
             min_deposit_vnd = $2,
             referral_reward_vnd = $3,
             referred_bonus_vnd = $4,
             referral_min_first_deposit_vnd = $5,
             quick_deposit_amounts = $6,
             smm_api_base_url = COALESCE($7, smm_api_base_url),
             smm_api_key = COALESCE($8, smm_api_key),
             smm_auto_push = COALESCE($9, smm_auto_push),
             smm_default_mode = COALESCE($10, smm_default_mode),
             smm_auto_refund_on_fail = COALESCE($11, smm_auto_refund_on_fail),
             updated_at = NOW()
         WHERE id = 1
         RETURNING *",
    )
    .bind(handle_clean)
    .bind(min_deposit_vnd)
    .bind(referral_reward_vnd)
    .bind(referred_bonus_vnd)
    .bind(referral_min_first_deposit_vnd)
    .bind(quick_deposit_amounts.trim())
    .bind(smm_api_base_url.map(|s| s.trim().trim_end_matches('/')))
    .bind(smm_api_key.map(str::trim))
    .bind(smm_auto_push)
    .bind(smm_default_mode)
    .bind(smm_auto_refund_on_fail)
    .fetch_one(pool)
    .await?;

    Ok(updated)
}

/// Update Partner Shop API (Server 3) & Telethon Auto-Sync configuration
/// and immediately recalculate sell prices ONLY for Server 3 (`partner_v1`) products using default markup.
#[allow(clippy::too_many_arguments)]
pub async fn update_partner_shop_settings(
    pool: &PgPool,
    base_url: &str,
    api_key: Option<&str>,
    enabled: bool,
    markup_vnd: i64,
    sync_interval_secs: i32,
    notify_changes: bool,
    auto_sync_worker_url: Option<&str>,
    telethon_auto_sync: Option<bool>,
    order_mode: Option<&str>,
    server3_visible: Option<bool>,
    server3_label: Option<&str>,
) -> Result<AppSettings, AppError> {
    if markup_vnd < 0 {
        return Err(AppError::Validation(
            "Giá chênh lệch (lợi nhuận) không được nhỏ hơn 0.".to_string(),
        ));
    }
    let clamped_interval = sync_interval_secs.clamp(30, 86_400);
    let clean_url = base_url.trim().trim_end_matches('/');
    if clean_url.is_empty() {
        return Err(AppError::Validation(
            "Base URL Shop đối tác không được để trống.".to_string(),
        ));
    }
    let clean_worker_url = auto_sync_worker_url.map(|u| u.trim().trim_end_matches('/'));
    if let Some(wu) = clean_worker_url {
        if !wu.is_empty() && !wu.starts_with("http://") && !wu.starts_with("https://") {
            return Err(AppError::Validation(
                "URL Worker Auto-Sync phải bắt đầu bằng https:// hoặc http://".to_string(),
            ));
        }
    }
    if let Some(mode) = order_mode {
        if !matches!(mode, "auto" | "manual") {
            return Err(AppError::Validation(
                "Chế độ xử lý đơn chỉ hỗ trợ: auto hoặc manual.".to_string(),
            ));
        }
    }
    let clean_label = server3_label
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let updated = sqlx::query_as::<_, AppSettings>(
        "UPDATE app_settings
         SET partner_shop_base_url = $1,
             partner_shop_api_key = COALESCE($2, partner_shop_api_key),
             partner_shop_enabled = $3,
             partner_shop_markup_vnd = $4,
             partner_shop_sync_interval_secs = $5,
             partner_shop_notify_changes = $6,
             auto_sync_worker_url = COALESCE($7, auto_sync_worker_url),
             telethon_auto_sync = COALESCE($8, telethon_auto_sync),
             partner_shop_order_mode = COALESCE($9, partner_shop_order_mode),
             server3_visible = COALESCE($10, server3_visible),
             server3_label = COALESCE($11, server3_label),
             updated_at = NOW()
         WHERE id = 1
         RETURNING *",
    )
    .bind(clean_url)
    .bind(api_key.map(str::trim).filter(|s| !s.is_empty()))
    .bind(enabled)
    .bind(markup_vnd)
    .bind(clamped_interval)
    .bind(notify_changes)
    .bind(clean_worker_url)
    .bind(telethon_auto_sync)
    .bind(order_mode)
    .bind(server3_visible)
    .bind(clean_label)
    .fetch_one(pool)
    .await?;

    // Recalculate sell_price_vnd ONLY for Server 3 (`partner_v1`) synced products that inherit global markup
    sqlx::query(
        "UPDATE partner_products
         SET sell_price_vnd = partner_price_vnd + $1,
             updated_at = NOW()
         WHERE provider_code = 'partner_v1' AND custom_markup_vnd IS NULL AND is_manual = FALSE",
    )
    .bind(markup_vnd)
    .execute(pool)
    .await?;

    Ok(updated)
}

/// Update Server 2 (`api.altivoxai.com/api/v1`) configuration
/// and immediately recalculate sell prices ONLY for Server 2 (`altivox`) products using default markup.
#[allow(clippy::too_many_arguments)]
pub async fn update_source2_settings(
    pool: &PgPool,
    base_url: &str,
    api_key: Option<&str>,
    enabled: bool,
    markup_vnd: i64,
    sync_interval_secs: i32,
    notify_changes: bool,
    order_mode: &str,
    server2_visible: Option<bool>,
    server2_label: Option<&str>,
) -> Result<AppSettings, AppError> {
    if markup_vnd < 0 {
        return Err(AppError::Validation(
            "Mức lời Server 2 không được nhỏ hơn 0.".to_string(),
        ));
    }
    let clean_url = base_url.trim().trim_end_matches('/');
    if clean_url.is_empty() || (!clean_url.starts_with("http://") && !clean_url.starts_with("https://")) {
        return Err(AppError::Validation(
            "Base URL Server 2 phải là URL hợp lệ (https://...).".to_string(),
        ));
    }
    if !matches!(order_mode, "auto" | "manual") {
        return Err(AppError::Validation(
            "Chế độ xử lý đơn Server 2 chỉ hỗ trợ: auto hoặc manual.".to_string(),
        ));
    }
    let clamped_interval = sync_interval_secs.clamp(30, 86_400);
    let clean_label = server2_label
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let updated = sqlx::query_as::<_, AppSettings>(
        "UPDATE app_settings
         SET source2_base_url = $1,
             source2_api_key = COALESCE($2, source2_api_key),
             source2_enabled = $3,
             source2_markup_vnd = $4,
             source2_sync_interval_secs = $5,
             source2_notify_changes = $6,
             source2_order_mode = $7,
             server2_visible = COALESCE($8, server2_visible),
             server2_label = COALESCE($9, server2_label),
             updated_at = NOW()
         WHERE id = 1
         RETURNING *",
    )
    .bind(clean_url)
    .bind(api_key.map(str::trim).filter(|s| !s.is_empty()))
    .bind(enabled)
    .bind(markup_vnd)
    .bind(clamped_interval)
    .bind(notify_changes)
    .bind(order_mode)
    .bind(server2_visible)
    .bind(clean_label)
    .fetch_one(pool)
    .await?;

    // Recalculate sell_price_vnd ONLY for Server 2 (`altivox`) synced products inheriting default markup
    sqlx::query(
        "UPDATE partner_products
         SET sell_price_vnd = partner_price_vnd + $1,
             updated_at = NOW()
         WHERE provider_code = 'altivox' AND custom_markup_vnd IS NULL AND is_manual = FALSE",
    )
    .bind(markup_vnd)
    .execute(pool)
    .await?;

    Ok(updated)
}

/// Update visibility & display labels for Server 1, Server 2, and Server 3.
pub async fn update_server_visibility(
    pool: &PgPool,
    server1_visible: bool,
    server1_label: &str,
    server2_visible: bool,
    server2_label: &str,
    server3_visible: bool,
    server3_label: &str,
) -> Result<AppSettings, AppError> {
    let s1 = server1_label.trim();
    let s2 = server2_label.trim();
    let s3 = server3_label.trim();
    if s1.is_empty() || s2.is_empty() || s3.is_empty() {
        return Err(AppError::Validation(
            "Tên hiển thị của các Server không được để trống.".to_string(),
        ));
    }

    let updated = sqlx::query_as::<_, AppSettings>(
        "UPDATE app_settings
         SET server1_visible = $1,
             server1_label = $2,
             server2_visible = $3,
             server2_label = $4,
             server3_visible = $5,
             server3_label = $6,
             updated_at = NOW()
         WHERE id = 1
         RETURNING *",
    )
    .bind(server1_visible)
    .bind(s1)
    .bind(server2_visible)
    .bind(s2)
    .bind(server3_visible)
    .bind(s3)
    .fetch_one(pool)
    .await?;

    Ok(updated)
}

/// Update default delivery format template, secondary info guide note, and image URL/asset.
pub async fn update_delivery_defaults(
    pool: &PgPool,
    default_delivery_template: &str,
    default_delivery_info_note: &str,
    default_delivery_image_url: &str,
) -> Result<AppSettings, AppError> {
    let tpl = default_delivery_template.trim();
    if tpl.is_empty() {
        return Err(AppError::Validation(
            "Mẫu tin nhắn giao hàng mặc định không được để trống.".to_string(),
        ));
    }

    let updated = sqlx::query_as::<_, AppSettings>(
        "UPDATE app_settings
         SET default_delivery_template = $1,
             default_delivery_info_note = $2,
             default_delivery_image_url = $3,
             updated_at = NOW()
         WHERE id = 1
         RETURNING *",
    )
    .bind(tpl)
    .bind(default_delivery_info_note.trim())
    .bind(default_delivery_image_url.trim())
    .fetch_one(pool)
    .await?;

    Ok(updated)
}
