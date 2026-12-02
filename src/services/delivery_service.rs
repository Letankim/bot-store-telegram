use teloxide::{
    prelude::*,
    types::{InlineKeyboardButton, InlineKeyboardMarkup, InputFile, ParseMode},
};
use url::Url;
use uuid::Uuid;

use crate::{
    bot::messages::{self, escape_html},
    domain::wallet::format_vnd,
    repo::{asset_repo, settings_repo},
    state::SharedState,
};

pub const DEFAULT_DELIVERY_TEMPLATE: &str =
    "✅ Đơn #{order_code} đã xong\n📦 {product_name}\n\n{items}";

#[derive(Debug, Clone)]
pub struct DeliveryContext {
    pub order_code: String,
    pub product_name: String,
    pub quantity: i32,
    pub price_vnd: i64,
    pub items: Vec<String>,
    pub admin_note: Option<String>,
    pub extract_link: Option<String>,
    pub support_handle: String,
}

fn replace_placeholders_safely(
    raw_template: &str,
    ctx: &DeliveryContext,
    wrap_items_in_code: bool,
) -> String {
    const TOK_ORDER: &str = "\x1E__DELIV_ORDER_CODE__\x1E";
    const TOK_PRODUCT: &str = "\x1E__DELIV_PROD_NAME__\x1E";
    const TOK_QTY: &str = "\x1E__DELIV_QTY__\x1E";
    const TOK_PRICE: &str = "\x1E__DELIV_PRICE__\x1E";
    const TOK_ITEMS: &str = "\x1E__DELIV_ITEMS__\x1E";
    const TOK_NOTE: &str = "\x1E__DELIV_NOTE__\x1E";
    const TOK_SUPPORT: &str = "\x1E__DELIV_SUPPORT__\x1E";

    let staged = raw_template
        .replace("{order_code}", TOK_ORDER)
        .replace("{product_name}", TOK_PRODUCT)
        .replace("{quantity}", TOK_QTY)
        .replace("{price}", TOK_PRICE)
        .replace("{items}", TOK_ITEMS)
        .replace("{admin_note}", TOK_NOTE)
        .replace("{support}", TOK_SUPPORT);

    let safe_base = messages::format_safe_telegram_html(&staged, &ctx.support_handle);

    let items_html = if ctx.items.is_empty() {
        ctx.admin_note
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|n| {
                let clean = messages::sanitize_telegram_handles(n, &ctx.support_handle);
                if wrap_items_in_code {
                    format!("<code>{}</code>", escape_html(&clean))
                } else {
                    escape_html(&clean)
                }
            })
            .unwrap_or_default()
    } else {
        ctx.items
            .iter()
            .map(|line| {
                let clean = messages::sanitize_telegram_handles(line.trim(), &ctx.support_handle);
                if wrap_items_in_code {
                    format!("<code>{}</code>", escape_html(&clean))
                } else {
                    escape_html(&clean)
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let note_html = ctx
        .admin_note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|n| messages::format_safe_telegram_html(n, &ctx.support_handle))
        .unwrap_or_default();

    let rendered = safe_base
        .replace(TOK_ORDER, &format!("<code>{}</code>", escape_html(&ctx.order_code)))
        .replace(TOK_PRODUCT, &format!("<b>{}</b>", escape_html(&ctx.product_name)))
        .replace(TOK_QTY, &ctx.quantity.to_string())
        .replace(TOK_PRICE, &format!("<b>{} đ</b>", format_vnd(ctx.price_vnd)))
        .replace(TOK_ITEMS, &items_html)
        .replace(TOK_NOTE, &note_html)
        .replace(TOK_SUPPORT, &messages::render_support_link_html(&ctx.support_handle));

    rendered.trim().to_string()
}

/// Render primary delivery message (Message 1) + optional secondary Info/Guide message (Message 2).
pub fn render_delivery_messages(
    template: &str,
    info_note: &str,
    ctx: &DeliveryContext,
) -> (String, Option<String>) {
    let tpl = if template.trim().is_empty() {
        DEFAULT_DELIVERY_TEMPLATE
    } else {
        template.trim()
    };

    let primary_html = replace_placeholders_safely(tpl, ctx, true);
    let secondary_html = if info_note.trim().is_empty() {
        None
    } else {
        let info_body = replace_placeholders_safely(info_note.trim(), ctx, true);
        if info_body.is_empty() {
            None
        } else {
            Some(format!(
                "📦 <b>{}</b>\n\n📋 <b>Thông tin:</b>\n{}",
                escape_html(&ctx.product_name),
                info_body
            ))
        }
    };

    (primary_html, secondary_html)
}

/// Pick effective non-empty value in order: override -> product -> global settings default.
pub fn resolve_effective_str(override_val: Option<&str>, product_val: &str, default_val: &str) -> String {
    if let Some(ov) = override_val.map(str::trim).filter(|s| !s.is_empty()) {
        return ov.to_string();
    }
    if !product_val.trim().is_empty() {
        return product_val.trim().to_string();
    }
    default_val.trim().to_string()
}

fn extract_local_asset_uuid(image_url: &str) -> Option<Uuid> {
    let trimmed = image_url.trim();
    let idx = trimmed.rfind("/api/v1/assets/")?;
    let tail = &trimmed[idx + "/api/v1/assets/".len()..];
    let uuid_part = tail.split(['?', '#']).next().unwrap_or(tail).trim();
    Uuid::parse_str(uuid_part).ok()
}

async fn send_photo_helper(
    state: &SharedState,
    chat_id: ChatId,
    image_url: &str,
    caption: Option<&str>,
) -> bool {
    let input_file = if let Some(asset_id) = extract_local_asset_uuid(image_url) {
        match asset_repo::find_asset_by_id(&state.pool, asset_id).await {
            Ok(Some(asset)) => {
                let fname = if asset.file_name.is_empty() {
                    "delivery.png".to_string()
                } else {
                    asset.file_name
                };
                Some(InputFile::memory(asset.data).file_name(fname))
            }
            _ => None,
        }
    } else {
        let resolved_url = if image_url.starts_with('/') {
            format!("{}{}", state.config.public_base_url, image_url)
        } else {
            image_url.to_string()
        };
        Url::parse(&resolved_url).ok().map(InputFile::url)
    };

    let Some(file) = input_file else {
        return false;
    };

    let mut req = state.bot.send_photo(chat_id, file);
    if let Some(cap) = caption {
        req = req.caption(cap).parse_mode(ParseMode::Html);
    }
    req.await.is_ok()
}

/// Send formatted 1-2 bubble Telegram delivery (+ optional image attachment) to customer.
/// Guarantees automatic fallback to text if image sending fails or caption exceeds Telegram's 1024-char limit.
pub async fn send_formatted_delivery_to_telegram(
    state: &SharedState,
    telegram_id: i64,
    ctx: &DeliveryContext,
    product_template: &str,
    product_info_note: &str,
    product_image_url: &str,
    template_override: Option<&str>,
    info_note_override: Option<&str>,
    image_url_override: Option<&str>,
) -> bool {
    if telegram_id <= 0 {
        return false;
    }

    let settings = settings_repo::get_settings(&state.pool).await.ok();
    let def_tpl = settings
        .as_ref()
        .map(|s| s.default_delivery_template.as_str())
        .unwrap_or(DEFAULT_DELIVERY_TEMPLATE);
    let def_info = settings
        .as_ref()
        .map(|s| s.default_delivery_info_note.as_str())
        .unwrap_or("");
    let def_img = settings
        .as_ref()
        .map(|s| s.default_delivery_image_url.as_str())
        .unwrap_or("");

    let eff_tpl = resolve_effective_str(template_override, product_template, def_tpl);
    let eff_info = resolve_effective_str(info_note_override, product_info_note, def_info);
    let eff_img = resolve_effective_str(image_url_override, product_image_url, def_img);

    let (primary_html, secondary_html) = render_delivery_messages(&eff_tpl, &eff_info, ctx);

    let chat_id = ChatId(telegram_id);
    let mut msg1 = state
        .bot
        .send_message(chat_id, primary_html)
        .parse_mode(ParseMode::Html);

    if let Some(ref link) = ctx.extract_link {
        if let Ok(parsed_url) = Url::parse(link) {
            msg1 = msg1.reply_markup(InlineKeyboardMarkup::new(vec![vec![
                InlineKeyboardButton::url("🔗 Mở link ưu đãi ngay", parsed_url),
            ]]));
        }
    }

    let sent_primary = msg1.await.is_ok();

    if !eff_img.is_empty() {
        match secondary_html {
            Some(ref sec) if sec.chars().count() <= 950 => {
                if !send_photo_helper(state, chat_id, &eff_img, Some(sec)).await {
                    let _ = state
                        .bot
                        .send_message(chat_id, sec.clone())
                        .parse_mode(ParseMode::Html)
                        .await;
                }
            }
            Some(ref sec) => {
                let _ = send_photo_helper(state, chat_id, &eff_img, None).await;
                let _ = state
                    .bot
                    .send_message(chat_id, sec.clone())
                    .parse_mode(ParseMode::Html)
                    .await;
            }
            None => {
                let _ = send_photo_helper(state, chat_id, &eff_img, None).await;
            }
        }
    } else if let Some(sec) = secondary_html {
        let _ = state
            .bot
            .send_message(chat_id, sec)
            .parse_mode(ParseMode::Html)
            .await;
    }

    sent_primary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_delivery_messages_matches_screenshot_format() {
        let ctx = DeliveryContext {
            order_code: "8365".to_string(),
            product_name: "CDK GG Pro Xiaomi 3 tháng · BH Login".to_string(),
            quantity: 1,
            price_vnd: 150_000,
            items: vec!["P3M-DXLZ-21AA-ZTEA-H6XD".to_string()],
            admin_note: None,
            extract_link: None,
            support_handle: "@kim12ad".to_string(),
        };
        let info = "Bảo hành active trong vòng 24 giờ kể từ khi mua key.\nHỗ trợ: @other_shop\nLưu ý không xóa <HSTT>!";
        let (msg1, msg2_opt) = render_delivery_messages(DEFAULT_DELIVERY_TEMPLATE, info, &ctx);

        assert!(msg1.contains("✅ Đơn #<code>8365</code> đã xong"));
        assert!(msg1.contains("📦 <b>CDK GG Pro Xiaomi 3 tháng · BH Login</b>"));
        assert!(msg1.contains("<code>P3M-DXLZ-21AA-ZTEA-H6XD</code>"));

        let msg2 = msg2_opt.expect("secondary message expected");
        assert!(msg2.contains("📋 <b>Thông tin:</b>"));
        assert!(msg2.contains("<a href=\"https://t.me/kim12ad\">@kim12ad</a>"));
        assert!(!msg2.contains("other_shop"));
        assert!(msg2.contains("&lt;HSTT&gt;"));
    }
}
