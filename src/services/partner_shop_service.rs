use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use reqwest::Client;
use serde::{Deserialize, Serialize};
use teloxide::{
    prelude::*,
    types::{InlineKeyboardButton, InlineKeyboardMarkup, ParseMode},
};
use uuid::Uuid;

use crate::{
    bot::{keyboards, messages, messages::escape_html},
    crypto::sha256_hex,
    domain::{
        gemini_plan::GeminiPlan,
        partner_shop::{PartnerOrder, PartnerProduct},
        user::User,
        wallet::format_vnd,
    },
    error::AppError,
    repo::{partner_repo, plan_repo, settings_repo, user_repo, wallet_repo},
    services::internal_source_client,
    state::SharedState,
};

#[derive(Debug, Clone, Serialize)]
pub struct PartnerBalanceInfo {
    pub balance: i64,
    pub currency: String,
    pub api_wallet: i64,
    pub telegram_wallet: i64,
}

#[derive(Debug, Clone, Deserialize)]
struct UpstreamCategory {
    name: Option<String>,
    emoji: Option<String>,
    sort: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
struct UpstreamProduct {
    id: i64,
    name: String,
    #[serde(default)]
    description: Option<String>,
    price: serde_json::Value,
    #[serde(default)]
    stock: i32,
    #[serde(rename = "type", default)]
    product_type: Option<String>,
    #[serde(default)]
    emoji: Option<String>,
    #[serde(default)]
    image_url: Option<String>,
    #[serde(default)]
    category: Option<UpstreamCategory>,
}

#[derive(Debug, Deserialize)]
struct UpstreamProductsResp {
    success: Option<bool>,
    #[serde(default)]
    products: Vec<UpstreamProduct>,
    error: Option<String>,
    message: Option<String>,
}

#[derive(Debug, Serialize)]
struct UpstreamBuyReq {
    product_id: i64,
    quantity: i32,
}

#[derive(Debug, Clone)]
pub struct PartnerBuyOutcome {
    pub items: Vec<String>,
    pub new_partner_balance: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PartnerSyncSummary {
    pub total_synced: usize,
    pub new_count: usize,
    pub price_changed_count: usize,
    pub restocked_count: usize,
    pub notifications_queued: usize,
}

#[derive(Debug, Clone)]
pub struct PartnerPurchaseOutcome {
    pub order: PartnerOrder,
    pub items: Vec<String>,
    pub remaining_balance_vnd: i64,
    pub is_pending_manual: bool,
}

fn has_word_token(up: &str, token: &str) -> bool {
    let bytes = up.as_bytes();
    let mut start = 0;
    while let Some(rel) = up[start..].find(token) {
        let idx = start + rel;
        let end = idx + token.len();
        let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn is_generic_or_outdated_emoji(e: &str) -> bool {
    matches!(e.trim(), "" | "📦" | "🛍️" | "🔹" | "💎" | "🌑" | "🔥")
}

/// True when a category or product belongs to Gemini / Google AI Pro spotlight family.
pub fn is_gemini_brand(text: &str) -> bool {
    let up = text.to_uppercase();
    up.contains("GEMINI")
        || up.contains("GG PRO")
        || up.contains("GOOGLE AI")
        || up.contains("GOOGLE ONE")
}

/// Infer the canonical brand emoji from a product or category name.
/// Specific brand names ALWAYS take precedence over generic words like CDK/KEY/TOKEN.
pub fn infer_brand_emoji(text: &str) -> Option<&'static str> {
    let up = text.to_uppercase();
    if is_gemini_brand(&up) {
        Some("♊")
    } else if up.contains("CHATGPT")
        || up.contains("OPENAI")
        || has_word_token(&up, "GPT")
        || up.contains("GPT-4")
        || up.contains("GPT4")
        || up.contains("GPT-5")
        || up.contains("GPT5")
    {
        Some("🤖")
    } else if up.contains("CLAUDE") || up.contains("ANTHROPIC") {
        Some("✴️")
    } else if up.contains("GROK") || has_word_token(&up, "XAI") {
        Some("🪐")
    } else if up.contains("CAPCUT") {
        Some("✂️")
    } else if up.contains("CANVA") {
        Some("🎨")
    } else if up.contains("SUNO") {
        Some("🎵")
    } else if up.contains("VEO3")
        || up.contains("VEO2")
        || has_word_token(&up, "VEO")
        || has_word_token(&up, "SORA")
        || up.contains("RUNWAY")
        || has_word_token(&up, "LUMA")
        || has_word_token(&up, "PIKA")
    {
        Some("🎬")
    } else if up.contains("KLING") {
        Some("🎞️")
    } else if up.contains("HIGG") {
        Some("🧬")
    } else if up.contains("CURSOR")
        || up.contains("WINDSURF")
        || up.contains("COPILOT")
        || up.contains("GITHUB")
        || up.contains("JETBRAINS")
        || up.contains("REPLIT")
        || has_word_token(&up, "TRAE")
    {
        Some("💻")
    } else if up.contains("HEYGEN") {
        Some("💠")
    } else if up.contains("ELEVENLABS") || up.contains("11LABS") {
        Some("🎙️")
    } else if up.contains("PERPLEXITY") {
        Some("🔍")
    } else if up.contains("ELSA") {
        Some("🗣️")
    } else if up.contains("DUOLINGO") {
        Some("🦉")
    } else if has_word_token(&up, "ZOOM") {
        Some("📹")
    } else if up.contains("OPEN ART")
        || up.contains("OPENART")
        || up.contains("MIDJOURNEY")
        || up.contains("LEONARDO")
        || up.contains("FREEPIK")
        || up.contains("IDEOGRAM")
        || has_word_token(&up, "FLUX")
    {
        Some("🖼️")
    } else if up.contains("GAMMA") {
        Some("📊")
    } else if up.contains("GRAMMARLY") || up.contains("QUILLBOT") {
        Some("✍️")
    } else if up.contains("NOTION") {
        Some("📝")
    } else if up.contains("ADOBE") || up.contains("PHOTOSHOP") || up.contains("PREMIERE") {
        Some("🖌️")
    } else if up.contains("MICROSOFT") || up.contains("OFFICE") || up.contains("WINDOWS") || has_word_token(&up, "365") {
        Some("🪟")
    } else if up.contains("YOUTUBE") || up.contains("YT PREMIUM") || has_word_token(&up, "YT") {
        Some("▶️")
    } else if up.contains("NETFLIX") {
        Some("🍿")
    } else if up.contains("SPOTIFY") || up.contains("APPLE MUSIC") || up.contains("TIDAL") {
        Some("🎧")
    } else if up.contains("TELEGRAM") {
        Some("✈️")
    } else if up.contains("DISCORD") || up.contains("NITRO") {
        Some("🎮")
    } else if has_word_token(&up, "VPN")
        || up.contains("NORD")
        || up.contains("EXPRESSVPN")
        || up.contains("SURFSHARK")
        || has_word_token(&up, "HMA")
    {
        Some("🛡️")
    } else if up.contains("ICLOUD") || up.contains("ONEDRIVE") || up.contains("DROPBOX") || up.contains("GOOGLE DRIVE") {
        Some("☁️")
    } else if up.contains("LINKEDIN") {
        Some("💼")
    } else if has_word_token(&up, "MUSE")
        || has_word_token(&up, "TOKEN")
        || has_word_token(&up, "CDK")
        || has_word_token(&up, "KEY")
    {
        Some("🔑")
    } else {
        None
    }
}

pub fn emoji_for_category(name: &str) -> &'static str {
    infer_brand_emoji(name).unwrap_or("📦")
}

pub fn resolve_category_emoji(category_name: &str, stored_emoji: Option<&str>) -> String {
    if let Some(brand) = infer_brand_emoji(category_name) {
        return brand.to_string();
    }
    if let Some(st) = stored_emoji.map(str::trim).filter(|s| !s.is_empty() && !is_generic_or_outdated_emoji(s)) {
        return st.to_string();
    }
    if let Some(st) = stored_emoji.map(str::trim).filter(|s| !s.is_empty()) {
        return st.to_string();
    }
    "📦".to_string()
}

pub fn resolve_product_emoji(
    product_name: &str,
    category_name: Option<&str>,
    stored_emoji: Option<&str>,
) -> String {
    if let Some(st) = stored_emoji
        .map(str::trim)
        .filter(|s| !s.is_empty() && !is_generic_or_outdated_emoji(s))
    {
        return st.to_string();
    }
    if let Some(brand) = infer_brand_emoji(product_name) {
        return brand.to_string();
    }
    if let Some(brand) = category_name.and_then(infer_brand_emoji) {
        return brand.to_string();
    }
    if let Some(st) = stored_emoji.map(str::trim).filter(|s| !s.is_empty()) {
        return st.to_string();
    }
    "🔹".to_string()
}

fn json_val_to_i64(v: &serde_json::Value) -> i64 {
    if let Some(i) = v.as_i64() {
        return i.max(0);
    }
    if let Some(f) = v.as_f64() {
        return (f.round() as i64).max(0);
    }
    if let Some(s) = v.as_str() {
        if let Ok(i) = s.trim().parse::<i64>() {
            return i.max(0);
        }
        if let Ok(f) = s.trim().parse::<f64>() {
            return (f.round() as i64).max(0);
        }
    }
    0
}

fn format_upstream_item(item: &serde_json::Value) -> String {
    if let Some(s) = item.as_str() {
        return s.trim().to_string();
    }
    if let Some(obj) = item.as_object() {
        // Common single-field shapes like { "data": "..." } or { "content": "..." } or { "key": "..." }
        for k in ["data", "content", "value", "key", "account", "code", "credential"] {
            if let Some(s) = obj.get(k).and_then(|v| v.as_str()) {
                if !s.trim().is_empty() {
                    return s.trim().to_string();
                }
            }
        }
        // Fallback: join key=val pairs cleanly
        let parts: Vec<String> = obj
            .iter()
            .filter_map(|(k, v)| match v {
                serde_json::Value::String(s) if !s.trim().is_empty() => Some(format!("{k}: {}", s.trim())),
                serde_json::Value::Number(n) => Some(format!("{k}: {n}")),
                _ => None,
            })
            .collect();
        if !parts.is_empty() {
            return parts.join(" | ");
        }
    }
    item.to_string()
}

/// Fetch Partner Shop live wallet balance (`GET /balance`).
pub async fn fetch_partner_balance(
    base_url: &str,
    api_key: &str,
) -> Result<PartnerBalanceInfo, AppError> {
    if api_key.trim().is_empty() {
        return Err(AppError::Validation(
            "Chưa cấu hình API Key Shop đối tác.".to_string(),
        ));
    }
    let url = format!("{}/balance", base_url.trim_end_matches('/'));
    let resp = Client::new()
        .get(&url)
        .header("X-API-Key", api_key.trim())
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| AppError::PaymentGateway(format!("Không thể kết nối Shop đối tác: {e}")))?;

    let val: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AppError::PaymentGateway(format!("Phản hồi số dư Shop đối tác không hợp lệ: {e}")))?;

    if val.get("success").and_then(|v| v.as_bool()) == Some(false) {
        let msg = val
            .get("message")
            .or_else(|| val.get("error"))
            .and_then(|v| v.as_str())
            .unwrap_or("API Key Shop đối tác không hợp lệ");
        return Err(AppError::PaymentGateway(msg.to_string()));
    }

    let balance = val.get("balance").map(json_val_to_i64).unwrap_or(0);
    let currency = val
        .get("currency")
        .and_then(|v| v.as_str())
        .unwrap_or("VND")
        .to_string();
    let api_wallet = val
        .get("wallets")
        .and_then(|w| w.get("api"))
        .map(json_val_to_i64)
        .unwrap_or(0);
    let telegram_wallet = val
        .get("wallets")
        .and_then(|w| w.get("telegram"))
        .map(json_val_to_i64)
        .unwrap_or(0);

    Ok(PartnerBalanceInfo {
        balance,
        currency,
        api_wallet,
        telegram_wallet,
    })
}

/// Call Partner Shop `POST /buy` to purchase digital goods (`account` / `key`) immediately.
pub async fn buy_partner_product_upstream(
    base_url: &str,
    api_key: &str,
    external_product_id: i64,
    quantity: i32,
) -> Result<PartnerBuyOutcome, AppError> {
    if api_key.trim().is_empty() {
        return Err(AppError::Validation(
            "Chưa cấu hình API Key Shop đối tác.".to_string(),
        ));
    }
    let url = format!("{}/buy", base_url.trim_end_matches('/'));
    let body = UpstreamBuyReq {
        product_id: external_product_id,
        quantity,
    };

    let resp = Client::new()
        .post(&url)
        .header("X-API-Key", api_key.trim())
        .json(&body)
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .map_err(|e| AppError::PaymentGateway(format!("Lỗi kết nối mua hàng từ Shop đối tác: {e}")))?;

    let status = resp.status();
    let val: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AppError::PaymentGateway(format!("Phản hồi mua hàng không hợp lệ ({status}): {e}")))?;

    if val.get("success").and_then(|v| v.as_bool()) != Some(true) {
        let msg = val
            .get("message")
            .or_else(|| val.get("error"))
            .and_then(|v| v.as_str())
            .unwrap_or("Shop đối tác từ chối đơn mua (hết hàng hoặc không đủ số dư)");
        return Err(AppError::PaymentGateway(msg.to_string()));
    }

    let raw_items = val
        .get("items")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    if raw_items.is_empty() {
        return Err(AppError::PaymentGateway(
            "Shop đối tác trả về danh sách sản phẩm rỗng.".to_string(),
        ));
    }

    let items: Vec<String> = raw_items.iter().map(format_upstream_item).collect();
    let new_partner_balance = val.get("new_balance").map(json_val_to_i64);

    Ok(PartnerBuyOutcome {
        items,
        new_partner_balance,
    })
}

/// Sync all products from Server 3 (`partner_v1`), recalculate sell prices using
/// configured markup, detect price/stock changes, and broadcast customer notifications when enabled.
pub async fn sync_partner_products(
    state: &SharedState,
    trigger_notifications: bool,
) -> Result<PartnerSyncSummary, AppError> {
    let settings = settings_repo::get_settings(&state.pool).await?;
    if settings.partner_shop_api_key.trim().is_empty() {
        return Err(AppError::Validation(
            "Chưa cấu hình API Key cho Server 3 trong mục Đồng bộ & Đối tác.".to_string(),
        ));
    }

    let url = format!("{}/products", settings.partner_shop_base_url.trim_end_matches('/'));
    let resp = Client::new()
        .get(&url)
        .header("X-API-Key", settings.partner_shop_api_key.trim())
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| AppError::PaymentGateway(format!("Không thể tải danh sách sản phẩm Server 3: {e}")))?;

    let parsed: UpstreamProductsResp = resp
        .json()
        .await
        .map_err(|e| AppError::PaymentGateway(format!("Dữ liệu sản phẩm Server 3 không hợp lệ: {e}")))?;

    if parsed.success == Some(false) {
        let msg = parsed
            .message
            .or(parsed.error)
            .unwrap_or_else(|| "API Server 3 báo lỗi khi tải sản phẩm".to_string());
        return Err(AppError::PaymentGateway(msg));
    }

    let had_existing = partner_repo::count_products_by_provider(&state.pool, "partner_v1").await? > 0;
    let existing_all = partner_repo::list_all_products_by_provider(&state.pool, "partner_v1").await?;

    let mut seen_external_keys: HashSet<String> = HashSet::new();
    let mut new_count = 0usize;
    let mut price_changed_count = 0usize;
    let mut restocked_count = 0usize;
    let mut pending_broadcasts: Vec<(String, InlineKeyboardMarkup)> = Vec::new();
    let mut admin_change_lines: Vec<String> = Vec::new();

    for ext in &parsed.products {
        let ext_key = ext.id.to_string();
        seen_external_keys.insert(ext_key.clone());
        let partner_price = json_val_to_i64(&ext.price);
        let prev = existing_all.iter().find(|p| p.external_key == ext_key);

        let cat_name = ext
            .category
            .as_ref()
            .and_then(|c| c.name.as_deref())
            .map(|s| messages::sanitize_product_text(s, &settings.support_handle));
        let raw_cat_emoji = ext.category.as_ref().and_then(|c| c.emoji.as_deref());
        let resolved_cat_emoji = cat_name
            .as_deref()
            .map(|cn| resolve_category_emoji(cn, raw_cat_emoji))
            .unwrap_or_else(|| resolve_category_emoji("SẢN PHẨM KHÁC", raw_cat_emoji));
        let cat_sort = ext.category.as_ref().and_then(|c| c.sort).unwrap_or(0);

        let clean_name = messages::sanitize_product_text(&ext.name, &settings.support_handle);
        let clean_desc = messages::sanitize_product_text(
            ext.description.as_deref().unwrap_or(""),
            &settings.support_handle,
        );
        let prod_emoji = infer_brand_emoji(&clean_name)
            .map(str::to_string)
            .unwrap_or_else(|| {
                resolve_product_emoji(
                    &clean_name,
                    cat_name.as_deref(),
                    ext.emoji.as_deref(),
                )
            });

        let updated = partner_repo::upsert_synced_product(
            &state.pool,
            "partner_v1",
            ext.id,
            &ext_key,
            &clean_name,
            &clean_desc,
            ext.product_type.as_deref().unwrap_or("account"),
            &prod_emoji,
            ext.image_url.as_deref(),
            None,
            cat_name.as_deref(),
            Some(resolved_cat_emoji.as_str()),
            cat_sort,
            0,
            "auto_stock",
            false,
            false,
            partner_price,
            settings.partner_shop_markup_vnd,
            ext.stock,
        )
        .await?;

        let can_notify = settings.server3_visible && updated.is_active && !updated.is_maintenance;

        match prev {
            None => {
                new_count += 1;
                if had_existing && can_notify && updated.stock > 0 {
                    let msg = format_new_partner_product_broadcast(&updated);
                    let kb = partner_product_broadcast_kb(&updated.id.to_string());
                    pending_broadcasts.push((msg, kb));
                    admin_change_lines.push(format!(
                        "🆕 Mới: <b>{}</b> — Giá bán: <b>{}đ</b> (Kho: {})",
                        escape_html(&updated.name),
                        format_vnd(updated.sell_price_vnd),
                        updated.stock
                    ));
                }
            }
            Some(old) => {
                let price_changed = old.sell_price_vnd != updated.sell_price_vnd;
                let stock_added = updated.stock - old.stock;

                if price_changed {
                    price_changed_count += 1;
                    admin_change_lines.push(format!(
                        "{} <b>{}</b>: {}đ → <b>{}đ</b> (Gốc: {}đ → {}đ)",
                        if updated.sell_price_vnd < old.sell_price_vnd { "📉 Giảm giá" } else { "📈 Tăng giá" },
                        escape_html(&updated.name),
                        format_vnd(old.sell_price_vnd),
                        format_vnd(updated.sell_price_vnd),
                        format_vnd(old.partner_price_vnd),
                        format_vnd(updated.partner_price_vnd),
                    ));
                    if can_notify && updated.stock > 0 {
                        let msg = format_price_change_broadcast(
                            &updated,
                            old.sell_price_vnd,
                            updated.sell_price_vnd,
                        );
                        let kb = partner_product_broadcast_kb(&updated.id.to_string());
                        pending_broadcasts.push((msg, kb));
                    }
                } else if stock_added > 0 {
                    restocked_count += 1;
                    admin_change_lines.push(format!(
                        "📦 Lên kho: <b>{}</b> (+{} → tổng {})",
                        escape_html(&updated.name),
                        stock_added,
                        updated.stock
                    ));
                    if can_notify {
                        let msg = format_partner_restock_broadcast(&updated, stock_added);
                        let kb = partner_product_broadcast_kb(&updated.id.to_string());
                        pending_broadcasts.push((msg, kb));
                    }
                }
            }
        }
    }

    // Mark ONLY Server 3 (`partner_v1`) synced products that disappeared from upstream as stock = 0
    for old in &existing_all {
        if !old.is_manual && !seen_external_keys.contains(&old.external_key) && old.stock > 0 {
            let _ = sqlx::query(
                "UPDATE partner_products
                 SET stock = 0, last_synced_at = NOW(), updated_at = NOW()
                 WHERE id = $1 AND provider_code = 'partner_v1' AND is_manual = FALSE",
            )
            .bind(old.id)
            .execute(&state.pool)
            .await;
        }
    }

    let notifications_queued = if trigger_notifications && settings.partner_shop_notify_changes {
        pending_broadcasts.len()
    } else {
        0
    };

    if notifications_queued > 0 {
        let state_bg = state.clone();
        tokio::spawn(async move {
            let Ok(tg_ids) = user_repo::list_all_active_telegram_ids(&state_bg.pool).await else {
                return;
            };
            for (text, kb) in pending_broadcasts.into_iter().take(5) {
                for &tg_id in &tg_ids {
                    let _ = state_bg
                        .bot
                        .send_message(ChatId(tg_id), &text)
                        .parse_mode(ParseMode::Html)
                        .reply_markup(kb.clone())
                        .await;
                    tokio::time::sleep(Duration::from_millis(40)).await;
                }
            }
        });
    }

    if !admin_change_lines.is_empty() {
        if let Some(admin_id) = state.config.admin_telegram_id {
            let summary_msg = format!(
                "🔄 <b>[{}] CẬP NHẬT TỰ ĐỘNG</b>\n\
                 ━━━━━━━━━━━━━━━━━━━━\n\
                 {}\n\n\
                 📢 Đã gửi thông báo khách: <b>{}</b>",
                escape_html(&settings.server3_label),
                admin_change_lines.into_iter().take(15).collect::<Vec<_>>().join("\n"),
                if notifications_queued > 0 { "Có" } else { "Không" }
            );
            let _ = state
                .bot
                .send_message(ChatId(admin_id), summary_msg)
                .parse_mode(ParseMode::Html)
                .await;
        }
    }

    Ok(PartnerSyncSummary {
        total_synced: parsed.products.len(),
        new_count,
        price_changed_count,
        restocked_count,
        notifications_queued,
    })
}

/// Sync all categories & products from Server 2 (`api.altivoxai.com/api/v1`, `provider_code = 'altivox'`),
/// apply Server 2 profit markup (default +70,000 VND) or per-product custom markup,
/// sanitize ALL external `@username` / `t.me/...` handles to `@kim12ad`,
/// and broadcast customer notifications when enabled.
pub async fn sync_source2_products(
    state: &SharedState,
    trigger_notifications: bool,
) -> Result<PartnerSyncSummary, AppError> {
    let settings = settings_repo::get_settings(&state.pool).await?;
    if settings.source2_api_key.trim().is_empty() {
        return Err(AppError::Validation(
            "Chưa cấu hình API Key cho Server 2 trong mục Đồng bộ & Đối tác.".to_string(),
        ));
    }

    let catalog = internal_source_client::fetch_catalog(
        &settings.source2_base_url,
        &settings.source2_api_key,
    )
    .await?;

    let mut cat_map: HashMap<String, (i32, String, String)> = HashMap::new();
    for c in &catalog.categories {
        let clean_cat = messages::sanitize_product_text(&c.name, &settings.support_handle);
        let em = resolve_category_emoji(&clean_cat, None);
        cat_map.insert(c.id.clone(), (c.position, em, clean_cat));
    }

    let had_existing = partner_repo::count_products_by_provider(&state.pool, "altivox").await? > 0;
    let existing_all = partner_repo::list_all_products_by_provider(&state.pool, "altivox").await?;

    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut new_count = 0usize;
    let mut price_changed_count = 0usize;
    let mut restocked_count = 0usize;
    let mut pending_broadcasts: Vec<(String, InlineKeyboardMarkup)> = Vec::new();
    let mut admin_change_lines: Vec<String> = Vec::new();

    for ext in &catalog.products {
        let ext_key = ext.id.trim().to_string();
        if ext_key.is_empty() {
            continue;
        }
        seen_keys.insert(ext_key.clone());
        let partner_price = internal_source_client::json_val_to_i64(&ext.price);
        let prev = existing_all.iter().find(|p| p.external_key == ext_key);

        let cat_entry = ext
            .category_id
            .as_ref()
            .and_then(|cid| cat_map.get(cid));
        let raw_cat_name = ext
            .category_name
            .as_deref()
            .or(ext.category.as_deref())
            .or_else(|| cat_entry.map(|e| e.2.as_str()))
            .unwrap_or("SẢN PHẨM KHÁC");
        let clean_cat_name = messages::sanitize_product_text(raw_cat_name, &settings.support_handle);
        let cat_emoji = cat_entry
            .map(|e| e.1.clone())
            .unwrap_or_else(|| resolve_category_emoji(&clean_cat_name, None));
        let cat_sort = cat_entry.map(|e| e.0).unwrap_or(999);

        let clean_name = messages::sanitize_product_text(&ext.name, &settings.support_handle);
        let clean_desc = messages::sanitize_product_text(
            ext.description.as_deref().unwrap_or(""),
            &settings.support_handle,
        );
        let prod_emoji = resolve_product_emoji(
            &clean_name,
            Some(&clean_cat_name),
            Some(&cat_emoji),
        );
        let d_mode = ext
            .delivery_mode
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("auto_stock");
        let needs_email = ext.requires_customer_email || d_mode == "add_mail";
        let prod_type = if needs_email || ext.is_upgrade_account {
            "upgrade"
        } else {
            "account"
        };
        let stock = ext.available.unwrap_or(0).max(0);

        let updated = partner_repo::upsert_synced_product(
            &state.pool,
            "altivox",
            0,
            &ext_key,
            &clean_name,
            &clean_desc,
            prod_type,
            &prod_emoji,
            None,
            ext.category_id.as_deref(),
            Some(&clean_cat_name),
            Some(cat_emoji.as_str()),
            cat_sort,
            ext.position,
            d_mode,
            ext.is_upgrade_account,
            needs_email,
            partner_price,
            settings.source2_markup_vnd,
            stock,
        )
        .await?;

        let can_notify = settings.server2_visible && updated.is_active && !updated.is_maintenance;

        match prev {
            None => {
                new_count += 1;
                if had_existing && can_notify && updated.stock > 0 {
                    let msg = format_new_partner_product_broadcast(&updated);
                    let kb = partner_product_broadcast_kb(&updated.id.to_string());
                    pending_broadcasts.push((msg, kb));
                    admin_change_lines.push(format!(
                        "🆕 Mới: <b>{}</b> — Giá bán: <b>{}đ</b> (Kho: {})",
                        escape_html(&updated.name),
                        format_vnd(updated.sell_price_vnd),
                        updated.stock
                    ));
                }
            }
            Some(old) => {
                let price_changed = old.sell_price_vnd != updated.sell_price_vnd;
                let stock_added = updated.stock - old.stock;

                if price_changed {
                    price_changed_count += 1;
                    admin_change_lines.push(format!(
                        "{} <b>{}</b>: {}đ → <b>{}đ</b> (Gốc: {}đ → {}đ)",
                        if updated.sell_price_vnd < old.sell_price_vnd { "📉 Giảm giá" } else { "📈 Tăng giá" },
                        escape_html(&updated.name),
                        format_vnd(old.sell_price_vnd),
                        format_vnd(updated.sell_price_vnd),
                        format_vnd(old.partner_price_vnd),
                        format_vnd(updated.partner_price_vnd),
                    ));
                    if can_notify && updated.stock > 0 {
                        let msg = format_price_change_broadcast(
                            &updated,
                            old.sell_price_vnd,
                            updated.sell_price_vnd,
                        );
                        let kb = partner_product_broadcast_kb(&updated.id.to_string());
                        pending_broadcasts.push((msg, kb));
                    }
                } else if stock_added > 0 {
                    restocked_count += 1;
                    admin_change_lines.push(format!(
                        "📦 Lên kho: <b>{}</b> (+{} → tổng {})",
                        escape_html(&updated.name),
                        stock_added,
                        updated.stock
                    ));
                    if can_notify {
                        let msg = format_partner_restock_broadcast(&updated, stock_added);
                        let kb = partner_product_broadcast_kb(&updated.id.to_string());
                        pending_broadcasts.push((msg, kb));
                    }
                }
            }
        }
    }

    // Mark ONLY Server 2 (`altivox`) synced products missing from upstream as stock = 0
    for old in &existing_all {
        if !old.is_manual && !seen_keys.contains(&old.external_key) && old.stock > 0 {
            let _ = sqlx::query(
                "UPDATE partner_products
                 SET stock = 0, last_synced_at = NOW(), updated_at = NOW()
                 WHERE id = $1 AND provider_code = 'altivox' AND is_manual = FALSE",
            )
            .bind(old.id)
            .execute(&state.pool)
            .await;
        }
    }

    let notifications_queued = if trigger_notifications && settings.source2_notify_changes {
        pending_broadcasts.len()
    } else {
        0
    };

    if notifications_queued > 0 {
        let state_bg = state.clone();
        tokio::spawn(async move {
            let Ok(tg_ids) = user_repo::list_all_active_telegram_ids(&state_bg.pool).await else {
                return;
            };
            for (text, kb) in pending_broadcasts.into_iter().take(5) {
                for &tg_id in &tg_ids {
                    let _ = state_bg
                        .bot
                        .send_message(ChatId(tg_id), &text)
                        .parse_mode(ParseMode::Html)
                        .reply_markup(kb.clone())
                        .await;
                    tokio::time::sleep(Duration::from_millis(40)).await;
                }
            }
        });
    }

    if !admin_change_lines.is_empty() {
        if let Some(admin_id) = state.config.admin_telegram_id {
            let summary_msg = format!(
                "🔄 <b>[{}] CẬP NHẬT TỰ ĐỘNG</b>\n\
                 ━━━━━━━━━━━━━━━━━━━━\n\
                 {}\n\n\
                 📢 Đã gửi thông báo khách: <b>{}</b>",
                escape_html(&settings.server2_label),
                admin_change_lines.into_iter().take(15).collect::<Vec<_>>().join("\n"),
                if notifications_queued > 0 { "Có" } else { "Không" }
            );
            let _ = state
                .bot
                .send_message(ChatId(admin_id), summary_msg)
                .parse_mode(ParseMode::Html)
                .await;
        }
    }

    Ok(PartnerSyncSummary {
        total_synced: catalog.products.len(),
        new_count,
        price_changed_count,
        restocked_count,
        notifications_queued,
    })
}

/// Spawn background Tokio task that periodically syncs products, prices & stock
/// independently for BOTH Server 2 (`altivox`) and Server 3 (`partner_v1`).
pub fn spawn_partner_shop_sync_worker(state: SharedState) {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(8)).await;
        let mut last_s2_sync: Option<Instant> = None;
        let mut last_s3_sync: Option<Instant> = None;

        loop {
            if let Ok(settings) = settings_repo::get_settings(&state.pool).await {
                let s2_interval =
                    Duration::from_secs(settings.source2_sync_interval_secs.clamp(30, 86_400) as u64);
                let s3_interval = Duration::from_secs(
                    settings.partner_shop_sync_interval_secs.clamp(30, 86_400) as u64,
                );

                if settings.source2_enabled && !settings.source2_api_key.trim().is_empty() {
                    let due = last_s2_sync
                        .map(|t| t.elapsed() >= s2_interval)
                        .unwrap_or(true);
                    if due {
                        last_s2_sync = Some(Instant::now());
                        match sync_source2_products(&state, true).await {
                            Ok(sum) => tracing::info!(
                                total = sum.total_synced,
                                new = sum.new_count,
                                price_changed = sum.price_changed_count,
                                restocked = sum.restocked_count,
                                "Server 2 periodic sync completed"
                            ),
                            Err(err) => tracing::warn!(error = ?err, "Server 2 periodic sync failed"),
                        }
                    }
                }

                if settings.partner_shop_enabled
                    && !settings.partner_shop_api_key.trim().is_empty()
                {
                    let due = last_s3_sync
                        .map(|t| t.elapsed() >= s3_interval)
                        .unwrap_or(true);
                    if due {
                        last_s3_sync = Some(Instant::now());
                        match sync_partner_products(&state, true).await {
                            Ok(sum) => tracing::info!(
                                total = sum.total_synced,
                                new = sum.new_count,
                                price_changed = sum.price_changed_count,
                                restocked = sum.restocked_count,
                                "Server 3 periodic sync completed"
                            ),
                            Err(err) => tracing::warn!(error = ?err, "Server 3 periodic sync failed"),
                        }
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
}

fn validate_customer_email_input(raw: &str) -> Result<String, AppError> {
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if lines.is_empty() {
        return Err(AppError::Validation(
            "Sản phẩm này yêu cầu nhập địa chỉ Email nhận kích hoạt.".to_string(),
        ));
    }
    for email in &lines {
        if email.contains(char::is_whitespace) || !email.contains('@') || !email.contains('.') {
            return Err(AppError::Validation(format!(
                "Email '{email}' không hợp lệ. Vui lòng nhập đúng định dạng Email (VD: tenban@gmail.com)."
            )));
        }
    }
    Ok(lines.join("\n"))
}

/// Validate & normalize customer form input according to product's `form_mode`:
/// - `none`: no input required
/// - `email_only`: valid email(s) -> `(Some(clean_email), None)`
/// - `mail_pass_2fa`: `email | pass` or `email | pass | 2fa` -> `(Some(primary_email), Some(normalized_plain))`
/// - `custom_note`: non-empty note/ID/link (<= 1000 chars) -> `(None, Some(clean_note))`
pub fn validate_partner_form_input(
    form_mode: &str,
    customer_email: Option<&str>,
    customer_input: Option<&str>,
) -> Result<(Option<String>, Option<String>), AppError> {
    let pick_non_empty = |a: Option<&str>, b: Option<&str>| -> String {
        a.map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| b.map(str::trim).filter(|s| !s.is_empty()))
            .unwrap_or("")
            .to_string()
    };

    match form_mode.trim() {
        "email_only" => {
            let raw = pick_non_empty(customer_email, customer_input);
            let clean = validate_customer_email_input(&raw)?;
            Ok((Some(clean), None))
        }
        "mail_pass_2fa" => {
            let raw = pick_non_empty(customer_input, customer_email);
            if raw.is_empty() {
                return Err(AppError::Validation(
                    "Sản phẩm này yêu cầu nhập tài khoản theo mẫu: email@gmail.com | mật_khẩu | mã_2FA (hoặc email | mật_khẩu nếu chưa bật 2FA).".to_string(),
                ));
            }
            if raw.chars().count() > 1000 {
                return Err(AppError::Validation(
                    "Thông tin tài khoản nhập quá dài (tối đa 1000 ký tự).".to_string(),
                ));
            }
            let mut normalized_lines = Vec::new();
            let mut emails = Vec::new();
            for line in raw.lines().map(str::trim).filter(|s| !s.is_empty()) {
                let parts: Vec<&str> = line
                    .split('|')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                if parts.len() < 2 {
                    return Err(AppError::Validation(
                        "Định dạng chưa đúng. Vui lòng gửi theo mẫu: email@gmail.com | mật_khẩu | mã_2FA (hoặc email | mật_khẩu nếu chưa bật 2FA).".to_string(),
                    ));
                }
                let mail = parts[0];
                if mail.contains(char::is_whitespace) || !mail.contains('@') || !mail.contains('.') {
                    return Err(AppError::Validation(format!(
                        "Email '{mail}' không hợp lệ. Phần đầu tiên trước dấu '|' phải là địa chỉ Email."
                    )));
                }
                emails.push(mail.to_string());
                normalized_lines.push(parts.join(" | "));
            }
            let summary_email = {
                let joined = emails.join(", ");
                if joined.chars().count() > 240 {
                    emails.into_iter().next().unwrap_or_default()
                } else {
                    joined
                }
            };
            Ok((Some(summary_email), Some(normalized_lines.join("\n"))))
        }
        "custom_note" => {
            let raw = pick_non_empty(customer_input, customer_email);
            if raw.is_empty() {
                return Err(AppError::Validation(
                    "Vui lòng nhập đầy đủ thông tin theo yêu cầu của sản phẩm.".to_string(),
                ));
            }
            if raw.chars().count() > 1000 {
                return Err(AppError::Validation(
                    "Thông tin nhập tối đa 1000 ký tự.".to_string(),
                ));
            }
            Ok((None, Some(raw)))
        }
        _ => Ok((None, None)),
    }
}

/// Dispatch purchase strictly to the owning provider's API (`altivox` -> Server 2, `partner_v1` -> Server 3)
/// and sanitize ALL delivered lines so no external `@username` or `t.me/...` leaks to customers.
async fn dispatch_to_owning_provider(
    settings: &crate::domain::settings::AppSettings,
    provider_code: &str,
    external_id: i64,
    external_key: &str,
    quantity: i32,
    order_code: &str,
    customer_email: Option<&str>,
) -> Result<(Vec<String>, Option<String>, Option<i64>), AppError> {
    match provider_code {
        "altivox" => {
            let outcome = internal_source_client::create_order(
                &settings.source2_base_url,
                &settings.source2_api_key,
                external_key,
                quantity,
                order_code,
                customer_email,
            )
            .await?;
            let sanitized_items = outcome
                .items
                .into_iter()
                .map(|line| messages::sanitize_telegram_handles(&line, &settings.support_handle))
                .collect();
            Ok((sanitized_items, outcome.order_code, None))
        }
        "partner_v1" => {
            let buy_res = buy_partner_product_upstream(
                &settings.partner_shop_base_url,
                &settings.partner_shop_api_key,
                external_id,
                quantity,
            )
            .await?;
            let sanitized_items = buy_res
                .items
                .into_iter()
                .map(|line| messages::sanitize_telegram_handles(&line, &settings.support_handle))
                .collect();
            Ok((sanitized_items, None, buy_res.new_partner_balance))
        }
        other => Err(AppError::PaymentGateway(format!(
            "Nguồn cung cấp '{other}' không được hỗ trợ."
        ))),
    }
}

/// Execute a Server 2 / Server 3 purchase:
/// - Validates server visibility & required form input (`none` | `email_only` | `mail_pass_2fa` | `custom_note`).
/// - Encrypts sensitive `customer_input` (`mail_pass_2fa` / `custom_note`) using AES-256-GCM.
/// - ACID TX: reserve stock + debit customer wallet + create `partner_orders` (`PENDING` if manual or requires admin form handling, `PROCESSING` if auto).
/// - If `manual` / form-based: keeps `PENDING` and notifies Admin with customer info for manual handling (or 1-click API push in `/admin`).
/// - If `auto`: dispatches strictly to the product's own API (`provider_code`), sanitizes delivered text (`@kim12ad`),
///   or executes ACID 100% refund on upstream failure.
pub async fn purchase_partner_product(
    state: &SharedState,
    user: User,
    product_id: Uuid,
    quantity: i32,
    customer_email: Option<String>,
    customer_input: Option<String>,
) -> Result<PartnerPurchaseOutcome, AppError> {
    if user.is_banned {
        return Err(AppError::Forbidden(
            "Tài khoản của bạn đã bị khóa, không thể mua hàng.".to_string(),
        ));
    }
    if !(1..=20).contains(&quantity) {
        return Err(AppError::Validation(
            "Số lượng mua mỗi lần từ 1 đến 20 sản phẩm.".to_string(),
        ));
    }

    let settings = settings_repo::get_settings(&state.pool).await?;
    let pre_prod = partner_repo::find_product_by_id(&state.pool, product_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Sản phẩm không còn tồn tại.".to_string()))?;

    let is_s2 = pre_prod.provider_code == "altivox";
    if is_s2 && !settings.server2_visible {
        return Err(AppError::Maintenance(format!(
            "{} hiện đang tạm đóng. Vui lòng chọn Server khác hoặc thử lại sau.",
            settings.server2_label
        )));
    }
    if !is_s2 && !settings.server3_visible {
        return Err(AppError::Maintenance(format!(
            "{} hiện đang tạm đóng. Vui lòng chọn Server khác hoặc thử lại sau.",
            settings.server3_label
        )));
    }

    let has_any_input = customer_email
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
        || customer_input
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
    let defer_input = pre_prod.form_mode != "none"
        && pre_prod.form_timing == "after_buy"
        && !has_any_input;

    let (clean_email, sensitive_plain) = if defer_input {
        (None, None)
    } else {
        validate_partner_form_input(
            &pre_prod.form_mode,
            customer_email.as_deref(),
            customer_input.as_deref(),
        )?
    };
    let (enc_input, input_nonce) = if let Some(ref plain) = sensitive_plain {
        let (ct, nc) = state.crypto.encrypt(plain)?;
        (Some(ct), Some(nc))
    } else {
        (None, None)
    };

    let order_mode = if is_s2 {
        settings.source2_order_mode.as_str()
    } else {
        settings.partner_shop_order_mode.as_str()
    };
    let force_manual = pre_prod.is_manual
        || defer_input
        || order_mode == "manual"
        || matches!(pre_prod.form_mode.as_str(), "mail_pass_2fa" | "custom_note")
        || (pre_prod.form_mode == "email_only" && !is_s2);

    if !force_manual {
        let key_missing = if is_s2 {
            settings.source2_api_key.trim().is_empty()
        } else {
            settings.partner_shop_api_key.trim().is_empty()
        };
        if key_missing {
            return Err(AppError::PaymentGateway(
                "Hệ thống cửa hàng tạm thời chưa sẵn sàng. Vui lòng thử lại sau.".to_string(),
            ));
        }
    }

    // Phase 1: ACID wallet debit + stock reservation
    let initial_status = if force_manual {
        "PENDING"
    } else {
        "PROCESSING"
    };
    let mut tx = state.pool.begin().await?;
    let product = partner_repo::reserve_stock_tx(&mut tx, product_id, quantity).await?;
    let total_sell_price = product.sell_price_vnd.saturating_mul(i64::from(quantity));
    if total_sell_price <= 0 {
        return Err(AppError::Validation("Giá sản phẩm không hợp lệ.".to_string()));
    }

    let wallet = wallet_repo::lock_by_user_id(&mut tx, user.id).await?;
    let order_code = format!(
        "SP{}",
        &Uuid::new_v4().simple().to_string()[..8].to_uppercase()
    );
    let idem_key = format!("partner_buy_{order_code}");
    let desc = format!("Mua {} x{}", product.name, quantity);

    let updated_wallet = wallet_repo::debit_wallet(
        &mut tx,
        &wallet,
        total_sell_price,
        "PARTNER_SHOP_PURCHASE",
        &idem_key,
        &desc,
    )
    .await?;

    let order = partner_repo::create_order_tx(
        &mut tx,
        &order_code,
        user.id,
        &product,
        quantity,
        initial_status,
        defer_input,
        clean_email.as_deref(),
        enc_input.as_deref(),
        input_nonce.as_deref(),
    )
    .await?;
    tx.commit().await?;

    let server_tag = if is_s2 {
        settings.server2_label.clone()
    } else {
        settings.server3_label.clone()
    };

    if force_manual {
        if let Some(admin_id) = state.config.admin_telegram_id {
            let cust_ident = if user.telegram_id > 0 {
                format!(
                    "{} (TG ID: <code>{}</code>)",
                    escape_html(&user.full_name),
                    user.telegram_id
                )
            } else {
                format!(
                    "{} (Web: <code>{}</code>)",
                    escape_html(&user.full_name),
                    escape_html(user.email.as_deref().unwrap_or("web"))
                )
            };
            let form_line = if defer_input {
                "\n• Trạng thái form: ⏳ <i>Đang chờ khách gửi thông tin sau khi mua</i>".to_string()
            } else if let Some(ref plain) = sensitive_plain {
                format!("\n• Thông tin khách gửi: <code>{}</code>", escape_html(plain))
            } else if let Some(e) = order.customer_email.as_deref() {
                format!("\n• Email khách gửi: <code>{}</code>", escape_html(e))
            } else {
                String::new()
            };
            let admin_msg = format!(
                "📥 <b>[{}] ĐƠN HÀNG MỚI CHỜ ADMIN XỬ LÝ!</b>\n\n\
                 • Mã đơn: <code>{}</code>\n\
                 • Sản phẩm: <b>{}</b> x{}\n\
                 • Khách hàng: {}{}\n\
                 • Thu khách: <b>{} đ</b> (Giá gốc: {} đ • Lời: +{} đ)\n\n\
                 👉 Vào <code>/admin</code> → <b>Đơn hàng</b> để bấm <b>Đẩy API</b> hoặc <b>Giao hàng thủ công</b>.",
                escape_html(&server_tag),
                order.order_code,
                escape_html(&order.product_name),
                order.quantity,
                cust_ident,
                form_line,
                format_vnd(order.total_sell_price_vnd),
                format_vnd(order.total_partner_cost_vnd),
                format_vnd(order.profit_vnd),
            );
            let _ = state
                .bot
                .send_message(ChatId(admin_id), admin_msg)
                .parse_mode(ParseMode::Html)
                .await;
        }

        return Ok(PartnerPurchaseOutcome {
            order,
            items: Vec::new(),
            remaining_balance_vnd: updated_wallet.balance_vnd,
            is_pending_manual: true,
        });
    }

    // Phase 2: Dispatch strictly to owning provider API (`altivox` vs `partner_v1`)
    match dispatch_to_owning_provider(
        &settings,
        &product.provider_code,
        product.external_id,
        &product.external_key,
        quantity,
        &order.order_code,
        clean_email.as_deref(),
    )
    .await
    {
        Ok((items, upstream_code, new_partner_balance)) => {
            let items_json =
                serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string());
            let (ciphertext, nonce) = state.crypto.encrypt(&items_json)?;
            let eff_img = crate::services::delivery_service::resolve_effective_str(
                None,
                &product.delivery_image_url,
                &settings.default_delivery_image_url,
            );
            let img_opt = if eff_img.is_empty() {
                None
            } else {
                Some(eff_img.as_str())
            };

            let completed = partner_repo::mark_order_completed(
                &state.pool,
                order.id,
                product.id,
                quantity,
                &ciphertext,
                &nonce,
                upstream_code.as_deref(),
                img_opt,
            )
            .await?;

            if let Some(admin_id) = state.config.admin_telegram_id {
                let partner_bal_line = new_partner_balance
                    .map(|b| format!("\n• Số dư ví nguồn còn: <b>{} đ</b>", format_vnd(b)))
                    .unwrap_or_default();
                let cust_ident = if user.telegram_id > 0 {
                    format!(
                        "{} (TG ID: <code>{}</code>)",
                        escape_html(&user.full_name),
                        user.telegram_id
                    )
                } else {
                    format!(
                        "{} (Web: <code>{}</code>)",
                        escape_html(&user.full_name),
                        escape_html(user.email.as_deref().unwrap_or("web"))
                    )
                };
                let form_line = if let Some(ref plain) = sensitive_plain {
                    format!("\n• Thông tin khách gửi: <code>{}</code>", escape_html(plain))
                } else if let Some(e) = completed.customer_email.as_deref() {
                    format!("\n• Email khách gửi: <code>{}</code>", escape_html(e))
                } else {
                    String::new()
                };
                let admin_msg = format!(
                    "🛍️ <b>[{}] ĐƠN HÀNG THÀNH CÔNG!</b>\n\n\
                     • Mã đơn: <code>{}</code>\n\
                     • Sản phẩm: <b>{}</b> x{}\n\
                     • Khách hàng: {}{}\n\
                     • Thu khách: <b>{} đ</b>\n\
                     • Giá gốc: <b>{} đ</b>\n\
                     • Lợi nhuận ròng: <b>+{} đ</b>{}",
                    escape_html(&server_tag),
                    completed.order_code,
                    escape_html(&completed.product_name),
                    completed.quantity,
                    cust_ident,
                    form_line,
                    format_vnd(completed.total_sell_price_vnd),
                    format_vnd(completed.total_partner_cost_vnd),
                    format_vnd(completed.profit_vnd),
                    partner_bal_line,
                );
                let _ = state
                    .bot
                    .send_message(ChatId(admin_id), admin_msg)
                    .parse_mode(ParseMode::Html)
                    .await;
            }

            Ok(PartnerPurchaseOutcome {
                order: completed,
                items,
                remaining_balance_vnd: updated_wallet.balance_vnd,
                is_pending_manual: false,
            })
        }
        Err(upstream_err) => {
            let err_str = upstream_err.to_string();
            tracing::error!(
                order_code = %order.order_code,
                provider = %product.provider_code,
                error = %err_str,
                "Upstream provider buy failed; executing automatic 100% refund"
            );

            let mut rtx = state.pool.begin().await?;
            let w_lock = wallet_repo::lock_by_user_id(&mut rtx, user.id).await?;
            let refund_idem = format!("partner_refund_{}", order.id);
            let refund_desc = format!("Hoàn 100% tiền đơn {} (tạm hết hàng)", order.order_code);
            let _ = wallet_repo::credit_wallet(
                &mut rtx,
                &w_lock,
                total_sell_price,
                false,
                "ORDER_REFUND",
                &refund_idem,
                &refund_desc,
            )
            .await?;
            let _ = partner_repo::mark_order_refunded_tx(
                &mut rtx,
                order.id,
                product.id,
                quantity,
                &err_str,
            )
            .await?;
            rtx.commit().await?;

            if let Some(admin_id) = state.config.admin_telegram_id {
                let alert = format!(
                    "🚨 <b>[{}] LỖI ĐẨY ĐƠN TỰ ĐỘNG!</b>\n\n\
                     • Mã đơn: <code>{}</code>\n\
                     • Sản phẩm: <b>{}</b> x{}\n\
                     • Lỗi nguồn: <i>{}</i>\n\n\
                     ↩️ Hệ thống đã <b>tự động hoàn 100% ({} đ)</b> về ví khách hàng.\n\
                     👉 Kiểm tra số dư ví nguồn trong <code>/admin</code>!",
                    escape_html(&server_tag),
                    order.order_code,
                    escape_html(&product.name),
                    quantity,
                    escape_html(&err_str),
                    format_vnd(total_sell_price),
                );
                let _ = state
                    .bot
                    .send_message(ChatId(admin_id), alert)
                    .parse_mode(ParseMode::Html)
                    .await;
            }

            Err(AppError::PaymentGateway(
                "Sản phẩm vừa tạm hết hàng hoặc hệ thống đang bận. Đã tự động hoàn 100% tiền về ví của bạn!".to_string(),
            ))
        }
    }
}

#[derive(Debug, Default)]
pub struct PartnerOrderInputSubmission<'a> {
    pub customer_email: Option<&'a str>,
    pub customer_input: Option<&'a str>,
    pub email: Option<&'a str>,
    pub password: Option<&'a str>,
    pub authenticator: Option<&'a str>,
    pub backup_codes: Option<&'a [String]>,
    pub custom_note: Option<&'a str>,
}

/// Submit deferred customer input AFTER purchasing an `after_buy` Server 2 / Server 3 product
/// or when Admin flagged an order to require customer input.
pub async fn submit_after_buy_partner_input(
    state: &SharedState,
    user: &User,
    order_id: Uuid,
    customer_email: Option<&str>,
    customer_input: Option<&str>,
) -> Result<(PartnerOrder, PartnerProduct, Option<String>), AppError> {
    submit_partner_order_input_structured(
        state,
        user,
        order_id,
        PartnerOrderInputSubmission {
            customer_email,
            customer_input,
            ..Default::default()
        },
    )
    .await
}

/// Submit structured or delimited customer input for a Server 2 / Server 3 order awaiting info.
pub async fn submit_partner_order_input_structured(
    state: &SharedState,
    user: &User,
    order_id: Uuid,
    sub: PartnerOrderInputSubmission<'_>,
) -> Result<(PartnerOrder, PartnerProduct, Option<String>), AppError> {
    let existing = partner_repo::find_order_by_id(&state.pool, order_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Không tìm thấy đơn hàng.".to_string()))?;

    if existing.user_id != user.id {
        return Err(AppError::Forbidden(
            "Bạn không có quyền cập nhật đơn hàng này.".to_string(),
        ));
    }
    if existing.status == "REFUNDED" || !existing.awaiting_customer_input {
        return Err(AppError::Conflict(
            "Đơn hàng này đã nhận thông tin hoặc đã hoàn tiền.".to_string(),
        ));
    }

    let product = partner_repo::find_product_by_id(&state.pool, existing.partner_product_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Sản phẩm không còn tồn tại.".to_string()))?;

    let req_fields =
        crate::domain::activation_order::parse_input_request_fields(&existing.input_request_fields);
    let was_admin_requested = existing.input_request_required;

    let (clean_email, sensitive_plain) = if !req_fields.is_empty() {
        let raw_line = sub
            .customer_input
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("");
        let pipe_parts: Vec<&str> = if raw_line.is_empty() {
            Vec::new()
        } else {
            raw_line.split('|').map(str::trim).collect()
        };

        let pick_idx = |field_name: &str| -> Option<&str> {
            req_fields
                .iter()
                .position(|f| f == field_name)
                .and_then(|idx| pipe_parts.get(idx).copied())
        };

        let eff_email = sub
            .email
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| sub.customer_email.map(str::trim).filter(|s| !s.is_empty()))
            .or_else(|| pick_idx("email"))
            .unwrap_or("");
        let eff_pass = sub
            .password
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| pick_idx("password"))
            .unwrap_or("");
        let eff_auth = sub
            .authenticator
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| pick_idx("authenticator"))
            .unwrap_or("");
        let backup_fallback_owned = pick_idx("backup_codes").map(|s| vec![s.to_string()]);
        let eff_backups = sub.backup_codes.or(backup_fallback_owned.as_deref());
        let eff_note = sub
            .custom_note
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                if req_fields.len() == 1 && req_fields[0] == "custom_note" {
                    (!raw_line.is_empty()).then_some(raw_line)
                } else {
                    pick_idx("custom_note")
                }
            })
            .unwrap_or("");

        let validated = crate::domain::activation_order::validate_and_format_requested_input(
            &req_fields,
            eff_email,
            eff_pass,
            eff_auth,
            eff_backups,
            eff_note,
        )?;
        (validated.summary_email, Some(validated.formatted_line))
    } else {
        validate_partner_form_input(&product.form_mode, sub.customer_email, sub.customer_input)?
    };

    let (enc_input, input_nonce) = if let Some(ref plain) = sensitive_plain {
        let (ct, nc) = state.crypto.encrypt(plain)?;
        (Some(ct), Some(nc))
    } else {
        (None, None)
    };

    let updated = partner_repo::update_order_customer_input(
        &state.pool,
        order_id,
        user.id,
        clean_email.as_deref(),
        enc_input.as_deref(),
        input_nonce.as_deref(),
    )
    .await?;

    let display_input = sensitive_plain.clone().or(clean_email.clone());

    if let Some(admin_id) = state.config.admin_telegram_id {
        let srv_tag = if product.provider_code == "altivox" {
            "Server 2"
        } else {
            "Server 3"
        };
        let input_line = display_input
            .as_deref()
            .map(|s| format!("\n📋 <b>Thông tin khách vừa gửi:</b>\n<code>{}</code>", escape_html(s)))
            .unwrap_or_default();
        let heading = if was_admin_requested {
            format!("[{srv_tag} • YÊU CẦU ADMIN] KHÁCH ĐÃ NHẬP THÔNG TIN ĐƠN!")
        } else {
            format!("[{srv_tag}] KHÁCH ĐÃ GỬI THÔNG TIN SAU KHI MUA!")
        };
        let admin_msg = format!(
            "📩 <b>{}</b>\n\n\
             • Mã đơn: <code>{}</code>\n\
             • Sản phẩm: <b>{}</b> x{}\n\
             • Khách hàng: <b>{}</b>{}\n\n\
             👉 Vào <code>/admin</code> để kiểm tra và xử lý cho khách!",
            escape_html(&heading),
            updated.order_code,
            escape_html(&updated.product_name),
            updated.quantity,
            escape_html(&user.full_name),
            input_line,
        );
        let _ = state
            .bot
            .send_message(ChatId(admin_id), admin_msg)
            .parse_mode(ParseMode::Html)
            .await;
    }

    Ok((updated, product, display_input))
}

#[allow(clippy::too_many_arguments)]
async fn notify_customer_partner_delivery(
    state: &SharedState,
    user_id: Uuid,
    order: &PartnerOrder,
    items: &[String],
    support_handle: &str,
    template_override: Option<&str>,
    info_note_override: Option<&str>,
    image_url_override: Option<&str>,
) -> crate::services::delivery_service::DeliveryReceipt {
    let user = user_repo::find_by_id(&state.pool, user_id).await.ok().flatten();
    let customer_tg_id = user.as_ref().and_then(|u| (u.telegram_id > 0).then_some(u.telegram_id));
    let customer_label = user
        .as_ref()
        .map(|u| u.full_name.as_str())
        .unwrap_or("Khách hàng");

    let prod = partner_repo::find_product_by_id(&state.pool, order.partner_product_id)
        .await
        .ok()
        .flatten();
    let (prod_tpl, prod_info, prod_img) = prod
        .as_ref()
        .map(|p| {
            (
                p.delivery_template.as_str(),
                p.delivery_info_note.as_str(),
                p.delivery_image_url.as_str(),
            )
        })
        .unwrap_or(("", "", ""));

    let ctx = crate::services::delivery_service::DeliveryContext {
        order_code: order.order_code.clone(),
        product_name: order.product_name.clone(),
        quantity: order.quantity,
        price_vnd: order.total_sell_price_vnd,
        items: items.to_vec(),
        admin_note: None,
        extract_link: None,
        support_handle: support_handle.to_string(),
    };

    crate::services::delivery_service::send_formatted_delivery_with_admin_copy(
        state,
        customer_tg_id,
        customer_label,
        &ctx,
        prod_tpl,
        prod_info,
        prod_img,
        template_override,
        info_note_override,
        image_url_override,
    )
    .await
}

/// Admin manually pushes a `PENDING` Server 2 / Server 3 order to its OWN provider API.
pub async fn admin_push_partner_order_to_api(
    state: &SharedState,
    order_id: Uuid,
) -> Result<(PartnerOrder, Vec<String>, crate::services::delivery_service::DeliveryReceipt), AppError> {
    let settings = settings_repo::get_settings(&state.pool).await?;
    let existing = partner_repo::find_order_by_id(&state.pool, order_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Không tìm thấy đơn hàng.".to_string()))?;
    let prod = partner_repo::find_product_by_id(&state.pool, existing.partner_product_id)
        .await
        .ok()
        .flatten();
    if prod.as_ref().map(|p| p.is_manual).unwrap_or(false)
        || existing.external_product_key.starts_with("manual_")
    {
        return Err(AppError::Validation(
            "Sản phẩm này do Admin tự thêm thủ công, không có trên API nguồn. Vui lòng dùng nút Giao hàng thủ công."
                .to_string(),
        ));
    }

    let order = partner_repo::mark_order_processing(&state.pool, order_id).await?;

    match dispatch_to_owning_provider(
        &settings,
        &order.provider_code,
        order.external_product_id,
        &order.external_product_key,
        order.quantity,
        &order.order_code,
        order.customer_email.as_deref(),
    )
    .await
    {
        Ok((items, upstream_code, _)) => {
            let items_json =
                serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string());
            let (ct, nonce) = state.crypto.encrypt(&items_json)?;
            let prod_img = prod
                .as_ref()
                .map(|p| p.delivery_image_url.as_str())
                .unwrap_or("");
            let eff_img = crate::services::delivery_service::resolve_effective_str(
                None,
                prod_img,
                &settings.default_delivery_image_url,
            );
            let img_opt = if eff_img.is_empty() {
                None
            } else {
                Some(eff_img.as_str())
            };

            let completed = partner_repo::mark_order_completed(
                &state.pool,
                order.id,
                order.partner_product_id,
                order.quantity,
                &ct,
                &nonce,
                upstream_code.as_deref(),
                img_opt,
            )
            .await?;

            let receipt = notify_customer_partner_delivery(
                state,
                completed.user_id,
                &completed,
                &items,
                &settings.support_handle,
                None,
                None,
                None,
            )
            .await;

            Ok((completed, items, receipt))
        }
        Err(err) => {
            let err_str = err.to_string();
            let _ = partner_repo::mark_order_error_note(
                &state.pool,
                order.id,
                "PENDING",
                &err_str,
            )
            .await;
            Err(AppError::PaymentGateway(format!(
                "Không thể đẩy đơn qua API ({err_str}). Đơn đã quay lại trạng thái PENDING để bạn xử lý hoặc hoàn tiền."
            )))
        }
    }
}

/// Admin manually completes a `PENDING` / `PROCESSING` Server 2 / Server 3 order with custom delivered text & optional format/notification flags.
#[allow(clippy::too_many_arguments)]
pub async fn admin_complete_partner_order_manual(
    state: &SharedState,
    order_id: Uuid,
    delivered_text: &str,
    template_override: Option<&str>,
    info_note_override: Option<&str>,
    image_url_override: Option<&str>,
    use_format: bool,
    notify_customer: bool,
) -> Result<(PartnerOrder, Vec<String>, crate::services::delivery_service::DeliveryReceipt), AppError> {
    let clean_raw = delivered_text.trim();
    let has_img_override = image_url_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some();
    if notify_customer && clean_raw.is_empty() && !has_img_override {
        return Err(AppError::Validation(
            "Vui lòng nhập nội dung tài khoản / key / kết quả bàn giao (hoặc chọn ảnh đính kèm) cho khách.".to_string(),
        ));
    }
    let order = partner_repo::find_order_by_id(&state.pool, order_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Không tìm thấy đơn hàng.".to_string()))?;
    if !matches!(order.status.as_str(), "PENDING" | "PROCESSING") {
        return Err(AppError::Conflict(
            "Chỉ có thể bàn giao đơn đang ở trạng thái PENDING hoặc PROCESSING.".to_string(),
        ));
    }

    let settings = settings_repo::get_settings(&state.pool).await?;
    let prod = partner_repo::find_product_by_id(&state.pool, order.partner_product_id)
        .await
        .ok()
        .flatten();
    let prod_img = prod
        .as_ref()
        .map(|p| p.delivery_image_url.as_str())
        .unwrap_or("");
    let eff_img = if use_format {
        crate::services::delivery_service::resolve_effective_str(
            image_url_override,
            prod_img,
            &settings.default_delivery_image_url,
        )
    } else {
        image_url_override.map(str::trim).unwrap_or("").to_string()
    };
    let img_opt = if eff_img.is_empty() {
        None
    } else {
        Some(eff_img.as_str())
    };

    let items: Vec<String> = if clean_raw.is_empty() {
        vec!["Đã hoàn tất thủ công (không gửi thông báo)".to_string()]
    } else {
        clean_raw
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| messages::sanitize_telegram_handles(s, &settings.support_handle))
            .collect()
    };

    let items_json = serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string());
    let (ct, nonce) = state.crypto.encrypt(&items_json)?;
    let completed = partner_repo::mark_order_completed(
        &state.pool,
        order.id,
        order.partner_product_id,
        order.quantity,
        &ct,
        &nonce,
        Some("MANUAL"),
        img_opt,
    )
    .await?;

    let receipt = if !notify_customer {
        crate::services::delivery_service::DeliveryReceipt::default()
    } else if use_format {
        notify_customer_partner_delivery(
            state,
            completed.user_id,
            &completed,
            &items,
            &settings.support_handle,
            template_override,
            info_note_override,
            image_url_override,
        )
        .await
    } else {
        let user = user_repo::find_by_id(&state.pool, completed.user_id)
            .await
            .ok()
            .flatten();
        let customer_tg_id = user.as_ref().and_then(|u| (u.telegram_id > 0).then_some(u.telegram_id));
        let customer_label = user
            .as_ref()
            .map(|u| u.full_name.as_str())
            .unwrap_or("Khách hàng");
        crate::services::delivery_service::send_raw_delivery_with_admin_copy(
            state,
            customer_tg_id,
            customer_label,
            &completed.order_code,
            &completed.product_name,
            completed.quantity,
            clean_raw,
            image_url_override,
            &settings.support_handle,
        )
        .await
    };

    Ok((completed, items, receipt))
}

/// Admin manually refunds a `PENDING` / `PROCESSING` Server 2 / Server 3 order (100% ACID refund).
pub async fn admin_refund_partner_order(
    state: &SharedState,
    order_id: Uuid,
    reason: &str,
) -> Result<PartnerOrder, AppError> {
    let clean_reason = reason.trim();
    if clean_reason.is_empty() {
        return Err(AppError::Validation(
            "Vui lòng nhập lý do hoàn tiền.".to_string(),
        ));
    }
    let order = partner_repo::find_order_by_id(&state.pool, order_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Không tìm thấy đơn hàng.".to_string()))?;
    if !matches!(order.status.as_str(), "PENDING" | "PROCESSING") {
        return Err(AppError::Conflict(
            "Đơn hàng đã hoàn tất hoặc đã hoàn tiền trước đó.".to_string(),
        ));
    }

    let settings = settings_repo::get_settings(&state.pool).await?;
    let mut rtx = state.pool.begin().await?;
    let w_lock = wallet_repo::lock_by_user_id(&mut rtx, order.user_id).await?;
    let refund_idem = format!("partner_admin_refund_{}", order.id);
    let refund_desc = format!("Hoàn 100% tiền đơn {} — {}", order.order_code, clean_reason);
    let updated_wallet = wallet_repo::credit_wallet(
        &mut rtx,
        &w_lock,
        order.total_sell_price_vnd,
        false,
        "ORDER_REFUND",
        &refund_idem,
        &refund_desc,
    )
    .await?;
    let refunded = partner_repo::mark_order_refunded_tx(
        &mut rtx,
        order.id,
        order.partner_product_id,
        order.quantity,
        clean_reason,
    )
    .await?;
    rtx.commit().await?;

    if let Ok(Some(user)) = user_repo::find_by_id(&state.pool, order.user_id).await {
        if user.telegram_id > 0 {
            let safe_reason = messages::format_safe_telegram_html(clean_reason, &settings.support_handle);
            let customer_msg = format!(
                "↩️ <b>ĐƠN HÀNG ĐÃ ĐƯỢC HOÀN TIỀN 100%</b>\n\n\
                 • Mã đơn: <code>{}</code>\n\
                 • Sản phẩm: <b>{}</b> x{}\n\
                 • Số tiền hoàn lại ví: <b>+{} đ</b>\n\
                 • Số dư ví hiện tại: <b>{} đ</b>\n\
                 • Lý do: <i>{}</i>\n\n\
                 🛟 Hỗ trợ: {}",
                refunded.order_code,
                escape_html(&refunded.product_name),
                refunded.quantity,
                format_vnd(refunded.total_sell_price_vnd),
                format_vnd(updated_wallet.balance_vnd),
                safe_reason,
                messages::render_support_link_html(&settings.support_handle),
            );
            let _ = state
                .bot
                .send_message(ChatId(user.telegram_id), customer_msg)
                .parse_mode(ParseMode::Html)
                .await;
        }
    }

    Ok(refunded)
}

/// Decrypt customer-submitted sensitive form input (`mail_pass_2fa` / `custom_note`) for Admin,
/// falling back to plaintext `customer_email` when applicable.
pub fn decrypt_order_customer_input(state: &SharedState, order: &PartnerOrder) -> Option<String> {
    if let (Some(ct), Some(nonce)) = (
        order.customer_input_encrypted.as_ref(),
        order.customer_input_nonce.as_ref(),
    ) {
        if let Ok(plain) = state.crypto.decrypt(ct, nonce) {
            let trimmed = plain.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    order
        .customer_email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

/// Decrypt delivered items for a completed PartnerOrder.
pub fn decrypt_order_items(state: &SharedState, order: &PartnerOrder) -> Vec<String> {
    let (Some(ct), Some(nonce)) = (order.items_encrypted.as_ref(), order.nonce.as_ref()) else {
        return Vec::new();
    };
    let Ok(raw) = state.crypto.decrypt(ct, nonce) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<String>>(&raw).unwrap_or_else(|_| vec![raw])
}

fn partner_product_broadcast_kb(product_id: &str) -> InlineKeyboardMarkup {
    InlineKeyboardMarkup::new(vec![vec![
        InlineKeyboardButton::callback("🛒 Mua ngay", format!("pprod:{product_id}")),
        InlineKeyboardButton::callback("📋 Xem sản phẩm khác", "back:plans"),
    ]])
}

fn format_partner_restock_broadcast(p: &PartnerProduct, added_qty: i32) -> String {
    let name = escape_html(&p.name);
    let prefix = if p.emoji.is_empty() { "✨" } else { &p.emoji };
    format!(
        "📢 <b>HÀNG MỚI VỪA LÊN KHO</b>\n\
         ━━━━━━━━━━━━━━━━━━━━\n\n\
         {prefix} <b>{name}</b>\n\n\
         📦 Sản phẩm: <b>{name}</b>\n\
         💵 Giá: <b>{}đ</b>\n\
         ✅ Vừa thêm: <b>{added_qty} sản phẩm</b>\n\
         📊 Kho hiện tại: <b>{} sản phẩm</b>",
        format_vnd(p.sell_price_vnd),
        p.stock,
    )
}

fn format_price_change_broadcast(p: &PartnerProduct, old_price: i64, new_price: i64) -> String {
    let name = escape_html(&p.name);
    let is_drop = new_price < old_price;
    let header = if is_drop {
        "🔥 <b>GIẢM GIÁ SẢN PHẨM!</b>"
    } else {
        "📢 <b>CẬP NHẬT GIÁ SẢN PHẨM</b>"
    };
    format!(
        "{header}\n\
         ━━━━━━━━━━━━━━━━━━━━\n\n\
         📦 Sản phẩm: <b>{name}</b>\n\
         💸 Giá cũ: <s>{}đ</s>\n\
         💵 Giá mới: <b>{}đ</b>\n\
         📊 Kho hiện tại: <b>{} sản phẩm</b>",
        format_vnd(old_price),
        format_vnd(new_price),
        p.stock,
    )
}

fn format_new_partner_product_broadcast(p: &PartnerProduct) -> String {
    let name = escape_html(&p.name);
    let prefix = if p.emoji.is_empty() { "🆕" } else { &p.emoji };
    format!(
        "🆕 <b>SẢN PHẨM MỚI VỪA LÊN KỆ</b>\n\
         ━━━━━━━━━━━━━━━━━━━━\n\n\
         {prefix} <b>{name}</b>\n\n\
         💵 Giá: <b>{}đ</b>\n\
         📊 Kho hiện tại: <b>{} sản phẩm</b>",
        format_vnd(p.sell_price_vnd),
        p.stock,
    )
}

// =============================================================================
// Automatic Telegram Message Ingestion Parser & Plan Upsert
// Parses partner bot alerts (e.g. "📢 HÀNG MỚI VỪA LÊN KHO ... Sản phẩm: ... Giá: ... Kho hiện tại: ...")
// =============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ParsedPartnerAlert {
    pub product_name: String,
    pub partner_price_vnd: i64,
    pub added_qty: i32,
    pub current_stock: i32,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IngestAlertOutcome {
    pub plan: GeminiPlan,
    pub created: bool,
    pub partner_price_vnd: i64,
    pub markup_vnd: i64,
    pub sell_price_vnd: i64,
    pub old_price_vnd: Option<i64>,
    pub old_stock: Option<i32>,
    pub broadcast_triggered: bool,
}

fn extract_first_integer(input: &str) -> Option<i64> {
    let mut buf = String::new();
    let mut started = false;
    for ch in input.chars() {
        if ch.is_ascii_digit() {
            buf.push(ch);
            started = true;
        } else if started && (ch == '.' || ch == ',') {
            // Thousands separator like 199.000đ or 75,000đ
            continue;
        } else if started {
            break;
        }
    }
    if buf.is_empty() {
        None
    } else {
        buf.parse::<i64>().ok()
    }
}

fn is_banner_or_divider_line(line: &str) -> bool {
    let lower = line.to_lowercase();
    if lower.contains("hàng mới vừa lên kho")
        || lower.contains("hang moi vua len kho")
        || lower.contains("giảm giá")
        || lower.contains("cập nhật giá")
        || lower.contains("chọn số lượng muốn mua")
        || lower.contains("chon so luong muon mua")
    {
        return true;
    }
    line.chars()
        .all(|c| matches!(c, '─' | '━' | '═' | '-' | '=' | '_' | ' ' | '•'))
}

fn strip_leading_decorations(line: &str) -> String {
    let trimmed = line.trim();
    // Strip leading non-alphanumeric symbols/emojis (like "📦  ", "✨ ", "🔹 ")
    let cleaned = trimmed.trim_start_matches(|c: char| !c.is_alphanumeric());
    if cleaned.is_empty() {
        trimmed.to_string()
    } else {
        cleaned.trim().to_string()
    }
}

/// Parse BOTH partner bot formats:
/// - Format A (Restock alert): `Sản phẩm: ... / Giá: 199.000đ / Vừa thêm: 51 / Kho hiện tại: 72`
/// - Format B (Product card): `📦 Google Al Ultra 5x (20 TB)| KBH / Danh mục: ... / Giá: 80.000đ / Còn hàng: 16 / <Mô tả>`
pub fn parse_partner_bot_alert(text: &str) -> Option<ParsedPartnerAlert> {
    let mut product_name: Option<String> = None;
    let mut first_title_candidate: Option<String> = None;
    let mut partner_price_vnd: Option<i64> = None;
    let mut added_qty: Option<i32> = None;
    let mut current_stock: Option<i32> = None;
    let mut desc_lines: Vec<String> = Vec::new();
    let mut seen_metadata = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if is_banner_or_divider_line(line) {
            continue;
        }
        let lower = line.to_lowercase();
        let mut is_meta_line = false;

        // Explicit product name markers
        for marker in ["sản phẩm:", "san pham:", "tên gói:", "gói:"] {
            if let Some(pos) = lower.find(marker) {
                let after = line[pos + marker.len()..].trim();
                if !after.is_empty() && product_name.is_none() {
                    product_name = Some(after.to_string());
                }
                is_meta_line = true;
                seen_metadata = true;
                break;
            }
        }
        if is_meta_line {
            continue;
        }

        // Price markers
        for marker in ["giá mới:", "giá bán:", "giá:", "gia:"] {
            if let Some(pos) = lower.find(marker) {
                let after = &line[pos + marker.len()..];
                if let Some(val) = extract_first_integer(after) {
                    if val >= 1_000 && partner_price_vnd.is_none() {
                        partner_price_vnd = Some(val);
                    }
                }
                is_meta_line = true;
                seen_metadata = true;
                break;
            }
        }
        if is_meta_line {
            continue;
        }

        // Added qty markers
        for marker in ["vừa thêm:", "vua them:", "thêm mới:"] {
            if let Some(pos) = lower.find(marker) {
                let after = &line[pos + marker.len()..];
                if let Some(val) = extract_first_integer(after) {
                    if added_qty.is_none() {
                        added_qty = Some(val.clamp(0, 1_000_000) as i32);
                    }
                }
                is_meta_line = true;
                seen_metadata = true;
                break;
            }
        }
        if is_meta_line {
            continue;
        }

        // Stock markers (includes "Còn hàng: 16")
        for marker in [
            "kho hiện tại:",
            "kho hien tai:",
            "còn hàng:",
            "con hang:",
            "tồn kho:",
            "ton kho:",
            "còn lại:",
            "số lượng:",
            "stock:",
        ] {
            if let Some(pos) = lower.find(marker) {
                let after = &line[pos + marker.len()..];
                if let Some(val) = extract_first_integer(after) {
                    if current_stock.is_none() {
                        current_stock = Some(val.clamp(0, 1_000_000) as i32);
                    }
                }
                is_meta_line = true;
                seen_metadata = true;
                break;
            }
        }
        if is_meta_line {
            continue;
        }

        // Other metadata lines to skip from description
        if lower.contains("danh mục:")
            || lower.contains("danh muc:")
            || lower.contains("loại:")
            || lower.contains("loai:")
        {
            seen_metadata = true;
            continue;
        }

        // First non-metadata, non-banner line before metadata = Product title candidate (Format B)
        if !seen_metadata && first_title_candidate.is_none() {
            let cleaned = strip_leading_decorations(line);
            if !cleaned.is_empty() {
                first_title_candidate = Some(cleaned);
                continue;
            }
        }

        // Lines after metadata = Product description
        if seen_metadata {
            desc_lines.push(line.to_string());
        }
    }

    let name = product_name.or(first_title_candidate)?;
    let price = partner_price_vnd?;
    let stock = current_stock.or(added_qty).unwrap_or(0);
    let added = added_qty.unwrap_or(0);
    let description = if desc_lines.is_empty() {
        None
    } else {
        Some(desc_lines.join("\n"))
    };

    Some(ParsedPartnerAlert {
        product_name: name,
        partner_price_vnd: price,
        added_qty: added,
        current_stock: stock,
        description,
    })
}

fn deterministic_auto_plan_code(product_name: &str) -> String {
    let norm = product_name
        .trim()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let hash = sha256_hex(&norm);
    format!("AUTO_{}", hash[..10].to_uppercase())
}

/// Ingest a partner bot message text (called automatically by 24/7 Telethon listener or Admin Bot forward),
/// calculate `sell_price = partner_price + partner_shop_markup_vnd` (default +30,000đ),
/// upsert into `gemini_plans` (`api_mode = 'manual'`, `form_mode = 'none'`),
/// and automatically broadcast price/restock alerts to all active Telegram customers!
pub async fn ingest_partner_alert_message(
    state: &SharedState,
    raw_text: &str,
    notify_customers: bool,
) -> Result<IngestAlertOutcome, AppError> {
    let parsed = parse_partner_bot_alert(raw_text).ok_or_else(|| {
        AppError::Validation(
            "Không nhận diện được định dạng thông báo sản phẩm (cần tối thiểu dòng 'Sản phẩm:' và 'Giá:').".to_string(),
        )
    })?;

    let settings = settings_repo::get_settings(&state.pool).await?;
    let markup_vnd = settings.partner_shop_markup_vnd.max(0);
    let sell_price_vnd = parsed.partner_price_vnd.saturating_add(markup_vnd);
    let clean_name = messages::sanitize_product_text(&parsed.product_name, &settings.support_handle);
    let clean_desc_opt = parsed
        .description
        .as_deref()
        .map(|d| messages::sanitize_product_text(d, &settings.support_handle));
    let code = deterministic_auto_plan_code(&clean_name);

    let existing: Option<GeminiPlan> =
        sqlx::query_as("SELECT * FROM gemini_plans WHERE code = $1")
            .bind(&code)
            .fetch_optional(&state.pool)
            .await?;

    let (plan, created, old_price, old_stock) = match existing {
        None => {
            let desc = clean_desc_opt.clone().unwrap_or_else(|| {
                format!(
                    "• Sản phẩm xử lý nhanh, hỗ trợ tận tình.\n• Liên hệ hỗ trợ: {}",
                    settings.support_handle
                )
            });
            let inserted = plan_repo::create_plan(
                &state.pool,
                &code,
                &clean_name,
                1,
                sell_price_vnd,
                parsed.current_stock,
                &desc,
                "manual",
                "none",
                "before_buy",
                "",
                "",
                "",
                "",
                50,
            )
            .await?;
            (inserted, true, None, None)
        }
        Some(prev) => {
            let updated = plan_repo::update_plan_full(
                &state.pool,
                prev.id,
                Some(&clean_name),
                None,
                Some(sell_price_vnd),
                Some(parsed.current_stock),
                None,
                clean_desc_opt.as_deref(),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .await?;
            (
                updated,
                false,
                Some(prev.price_vnd),
                Some(prev.available_stock),
            )
        }
    };

    let mut broadcast_msg: Option<String> = None;
    if notify_customers && settings.partner_shop_notify_changes && plan.is_active && !plan.is_maintenance {
        if created && plan.available_stock > 0 {
            let added = parsed.added_qty.max(plan.available_stock);
            broadcast_msg = Some(messages::restock_broadcast_message(&plan, added));
        } else if let Some(prev_price) = old_price {
            if prev_price != plan.price_vnd {
                let header = if plan.price_vnd < prev_price {
                    "🔥 <b>GIẢM GIÁ SẢN PHẨM!</b>"
                } else {
                    "📢 <b>CẬP NHẬT GIÁ SẢN PHẨM</b>"
                };
                broadcast_msg = Some(format!(
                    "{header}\n\
                     ━━━━━━━━━━━━━━━━━━━━\n\n\
                     📦 Sản phẩm: <b>{}</b>\n\
                     💸 Giá cũ: <s>{}đ</s>\n\
                     💵 Giá mới: <b>{}đ</b>\n\
                     📊 Kho hiện tại: <b>{} tài khoản</b>",
                    escape_html(&plan.name),
                    format_vnd(prev_price),
                    format_vnd(plan.price_vnd),
                    plan.available_stock,
                ));
            } else {
                let prev_stk = old_stock.unwrap_or(0);
                let added = if parsed.added_qty > 0 {
                    parsed.added_qty
                } else {
                    plan.available_stock - prev_stk
                };
                if added > 0 {
                    broadcast_msg = Some(messages::restock_broadcast_message(&plan, added));
                }
            }
        }
    }

    let broadcast_triggered = broadcast_msg.is_some();
    if let Some(bc_text) = broadcast_msg {
        let state_bg = state.clone();
        let pid_str = plan.id.to_string();
        tokio::spawn(async move {
            let Ok(tg_ids) = user_repo::list_all_active_telegram_ids(&state_bg.pool).await else {
                return;
            };
            let kb = keyboards::restock_broadcast_keyboard(&pid_str);
            for tg_id in tg_ids {
                let _ = state_bg
                    .bot
                    .send_message(ChatId(tg_id), &bc_text)
                    .parse_mode(ParseMode::Html)
                    .reply_markup(kb.clone())
                    .await;
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        });
    }

    if let Some(admin_id) = state.config.admin_telegram_id {
        let action_tag = if created { "🆕 ĐÃ TẠO SẢN PHẨM MỚI" } else { "🔄 ĐÃ CẬP NHẬT SẢN PHẨM" };
        let admin_note = format!(
            "🤖 <b>[AUTO-SYNC] {action_tag}</b>\n\n\
             • Sản phẩm: <b>{}</b> (<code>{}</code>)\n\
             • Giá gốc đối tác: <b>{}đ</b> + lời <b>{}đ</b>\n\
             • Giá bán ra shop: <b>{}đ</b>\n\
             • Kho hiện tại: <b>{}</b>\n\
             • Đã báo khách hàng: <b>{}</b>",
            escape_html(&plan.name),
            plan.code,
            format_vnd(parsed.partner_price_vnd),
            format_vnd(markup_vnd),
            format_vnd(sell_price_vnd),
            plan.available_stock,
            if broadcast_triggered { "Có" } else { "Không" },
        );
        let _ = state
            .bot
            .send_message(ChatId(admin_id), admin_note)
            .parse_mode(ParseMode::Html)
            .await;
    }

    Ok(IngestAlertOutcome {
        plan,
        created,
        partner_price_vnd: parsed.partner_price_vnd,
        markup_vnd,
        sell_price_vnd,
        old_price_vnd: old_price,
        old_stock,
        broadcast_triggered,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_partner_restock_alerts() {
        let msg1 = "📢 HÀNG MỚI VỪA LÊN KHO\n────────────────────\n\n✨ 500$ API CLAUDE 30D (FW)\n\n📦 Sản phẩm: 500$ API CLAUDE 30D (FW)\n💵 Giá: 199.000đ\n✅ Vừa thêm: 51 tài khoản\n📊 Kho hiện tại: 72 tài khoản";
        let p1 = parse_partner_bot_alert(msg1).unwrap();
        assert_eq!(p1.product_name, "500$ API CLAUDE 30D (FW)");
        assert_eq!(p1.partner_price_vnd, 199_000);
        assert_eq!(p1.added_qty, 51);
        assert_eq!(p1.current_stock, 72);

        let msg2 = "📢 HÀNG MỚI VỪA LÊN KHO\n📦 Sản phẩm: 🔥 Netflix - Slot Netflix 4K Private 1M (FW)\n💵 Giá: 75.000đ\n✅ Vừa thêm: 48 tài khoản\n📊 Kho hiện tại: 50 tài khoản";
        let p2 = parse_partner_bot_alert(msg2).unwrap();
        assert_eq!(p2.product_name, "🔥 Netflix - Slot Netflix 4K Private 1M (FW)");
        assert_eq!(p2.partner_price_vnd, 75_000);
        assert_eq!(p2.added_qty, 48);
        assert_eq!(p2.current_stock, 50);

        let msg3 = "📦  Google Al Ultra 5x (20 TB)| KBH\n\n📂 Danh mục: GEMINI ULTRA 5X , 20X \n💰 Giá: 80.000đ / 1 cái\n📦 Loại: 📧 Tài khoản\n📊 Còn hàng: 16\n\nAi muốn nhanh thì tạo ID Apple mới gửi cho nhanh\nGửi tk mk gmail để admin kích hoạt\nFullmodel Antigravity veo3 10.000 credit\n\n🛒 Chọn số lượng muốn mua:";
        let p3 = parse_partner_bot_alert(msg3).unwrap();
        assert_eq!(p3.product_name, "Google Al Ultra 5x (20 TB)| KBH");
        assert_eq!(p3.partner_price_vnd, 80_000);
        assert_eq!(p3.current_stock, 16);
        assert!(p3.description.as_deref().unwrap().contains("Fullmodel Antigravity veo3"));
    }

    #[test]
    fn test_validate_partner_form_input_all_modes() {
        // none
        let res_none = validate_partner_form_input("none", Some("ignored@gmail.com"), None).unwrap();
        assert_eq!(res_none, (None, None));

        // email_only
        let res_email = validate_partner_form_input("email_only", Some("  user1@gmail.com "), None).unwrap();
        assert_eq!(res_email.0.as_deref(), Some("user1@gmail.com"));
        assert!(res_email.1.is_none());
        assert!(validate_partner_form_input("email_only", Some("invalid-email"), None).is_err());

        // mail_pass_2fa (with 2FA and without 2FA)
        let res_full = validate_partner_form_input(
            "mail_pass_2fa",
            None,
            Some(" customer1@gmail.com | Secret@123 | ABCD EFGH 1234 "),
        )
        .unwrap();
        assert_eq!(res_full.0.as_deref(), Some("customer1@gmail.com"));
        assert_eq!(
            res_full.1.as_deref(),
            Some("customer1@gmail.com | Secret@123 | ABCD EFGH 1234")
        );

        let res_two = validate_partner_form_input(
            "mail_pass_2fa",
            None,
            Some("customer2@gmail.com|Pass456"),
        )
        .unwrap();
        assert_eq!(res_two.0.as_deref(), Some("customer2@gmail.com"));
        assert_eq!(res_two.1.as_deref(), Some("customer2@gmail.com | Pass456"));

        assert!(validate_partner_form_input("mail_pass_2fa", None, Some("onlymail@gmail.com")).is_err());
        assert!(validate_partner_form_input("mail_pass_2fa", None, Some("not-an-email | pass123")).is_err());

        // custom_note
        let res_note = validate_partner_form_input(
            "custom_note",
            None,
            Some("  Link Canva: canva.com/team123 "),
        )
        .unwrap();
        assert!(res_note.0.is_none());
        assert_eq!(res_note.1.as_deref(), Some("Link Canva: canva.com/team123"));
        assert!(validate_partner_form_input("custom_note", None, Some("   ")).is_err());
    }

    #[test]
    fn test_brand_emoji_resolution_accuracy() {
        // Brand spotlight helper
        assert!(is_gemini_brand("CDK Gemini Pro Xiaomi 3 tháng (NW)"));
        assert!(is_gemini_brand("GG Pro 12 tháng"));
        assert!(is_gemini_brand("Google One AI Premium"));
        assert!(!is_gemini_brand("ChatGPT Plus 1M"));

        // Specific brands beat generic CDK / KEY / TOKEN tokens
        assert_eq!(infer_brand_emoji("CDK Gemini Pro Xiaomi 3 tháng (NW)"), Some("♊"));
        assert_eq!(infer_brand_emoji("Gemini Pro Chính Chủ 6 Tháng"), Some("♊"));
        assert_eq!(infer_brand_emoji("GG Pro 12 Tháng"), Some("♊"));
        assert_eq!(infer_brand_emoji("Key ChatGPT Plus 1M"), Some("🤖"));
        assert_eq!(infer_brand_emoji("GPT-4o Team Invite"), Some("🤖"));
        assert_eq!(infer_brand_emoji("Claude Max 20x"), Some("✴️"));
        assert_eq!(infer_brand_emoji("GROK SUPER"), Some("🪐"));
        assert_eq!(infer_brand_emoji("CAPCUT PRO"), Some("✂️"));
        assert_eq!(infer_brand_emoji("Canva Pro 1 năm"), Some("🎨"));
        assert_eq!(infer_brand_emoji("Suno AI Credits"), Some("🎵"));
        assert_eq!(infer_brand_emoji("VEO3 ULTRA"), Some("🎬"));
        assert_eq!(infer_brand_emoji("KLING AI"), Some("🎞️"));
        assert_eq!(infer_brand_emoji("HIGGFSFIELD"), Some("🧬"));
        assert_eq!(infer_brand_emoji("CURSOR PRO"), Some("💻"));
        assert_eq!(infer_brand_emoji("HEYGEN CREATOR"), Some("💠"));
        assert_eq!(infer_brand_emoji("ELEVENLABS"), Some("🎙️"));
        assert_eq!(infer_brand_emoji("PERPLEXITY PRO"), Some("🔍"));
        assert_eq!(infer_brand_emoji("ELSA SPEAK"), Some("🗣️"));
        assert_eq!(infer_brand_emoji("ZOOM PRO"), Some("📹"));
        assert_eq!(infer_brand_emoji("OPEN ART"), Some("🖼️"));
        assert_eq!(infer_brand_emoji("GAMMA AI"), Some("📊"));
        assert_eq!(infer_brand_emoji("YouTube Premium"), Some("▶️"));
        assert_eq!(infer_brand_emoji("Netflix 4K"), Some("🍿"));
        assert_eq!(infer_brand_emoji("Spotify Premium"), Some("🎧"));
        assert_eq!(infer_brand_emoji("Muse - 1 Billion Tokens (NW)"), Some("🔑"));

        // Avoid short token false positives
        assert_eq!(infer_brand_emoji("Mythical Pack"), None);
        assert_eq!(infer_brand_emoji("Monkey Bundle"), None);

        // Category resolution replaces outdated generic defaults, preserves unknown custom emojis
        assert_eq!(resolve_category_emoji("GEMINI PRO", Some("💎")), "♊");
        assert_eq!(resolve_category_emoji("GROK SUPER", Some("🌑")), "🪐");
        assert_eq!(resolve_category_emoji("CAPCUT PRO", Some("🎬")), "✂️");
        assert_eq!(resolve_category_emoji("CUSTOM CAT", Some("🛸")), "🛸");

        // Product resolution upgrades generic stored emoji, respects intentional custom non-generic emoji
        assert_eq!(
            resolve_product_emoji("CDK Gemini Pro Xiaomi 3 tháng", Some("GEMINI PRO"), Some("💎")),
            "♊"
        );
        assert_eq!(
            resolve_product_emoji("Slot GPT Plus 1M", None, Some("🛍️")),
            "🤖"
        );
        assert_eq!(
            resolve_product_emoji("Custom VIP Service", None, Some("🛸")),
            "🛸"
        );
    }
}
