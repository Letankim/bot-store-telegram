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

pub fn extract_local_asset_uuid(image_url: &str) -> Option<Uuid> {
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeliveryReceipt {
    pub sent_to_customer: bool,
    pub sent_to_admin: bool,
}

pub fn format_completion_feedback(prefix: &str, receipt: DeliveryReceipt, has_admin_tg: bool) -> String {
    match (receipt.sent_to_customer, receipt.sent_to_admin) {
        (true, true) => format!("{prefix} & gửi tin nhắn Telegram cho cả khách hàng và Admin!"),
        (true, false) if has_admin_tg => {
            format!("{prefix} & gửi Telegram cho khách (không gửi được bản sao cho Admin).")
        }
        (true, false) => format!("{prefix} & gửi tin nhắn Telegram cho khách hàng!"),
        (false, true) => {
            format!("{prefix} & gửi bản sao cho Admin (khách Web hoặc chưa nhận được Telegram).")
        }
        (false, false) => format!("{prefix} (đã lưu vào lịch sử đơn hàng)."),
    }
}

pub fn build_admin_mirror_header(
    order_code: &str,
    product_name: &str,
    quantity: i32,
    customer_label: &str,
    customer_telegram_id: Option<i64>,
    sent_to_customer: bool,
    is_same_as_admin: bool,
) -> String {
    let valid_tg_id = customer_telegram_id.filter(|&id| id > 0);
    let clean_label = if customer_label.trim().is_empty() {
        "Khách hàng"
    } else {
        customer_label.trim()
    };

    let customer_ident = if let Some(tg_id) = valid_tg_id {
        format!(
            "<b>{}</b> (TG ID: <code>{}</code>)",
            escape_html(clean_label),
            tg_id
        )
    } else {
        format!(
            "<b>{}</b> (Khách Web — chưa liên kết Telegram)",
            escape_html(clean_label)
        )
    };

    let status_line = if valid_tg_id.is_none() {
        "ℹ️ Khách đặt qua Web (đã lưu vào Lịch sử đơn Web)"
    } else if sent_to_customer {
        "✅ Đã gửi Telegram cho khách thành công"
    } else {
        "⚠️ Chưa gửi được tới khách (khách có thể đã chặn bot)"
    };

    let footer_line = if is_same_as_admin && sent_to_customer {
        "ℹ️ <i>Tài khoản nhận đơn trùng với Admin nên tin nhắn thực tế đã hiển thị ngay phía trên.</i>"
    } else {
        "👇 <i>Nội dung thực tế khách nhận được ở ngay bên dưới:</i>"
    };

    format!(
        "🛡️ <b>[ADMIN] BẢN SAO GIAO HÀNG ĐƠN #<code>{}</code></b>\n\
         • Sản phẩm: <b>{}</b> x{}\n\
         • Khách hàng: {}\n\
         • Trạng thái gửi khách: {}\n\n\
         {}",
        escape_html(order_code),
        escape_html(product_name),
        quantity.max(1),
        customer_ident,
        status_line,
        footer_line,
    )
}

async fn resolve_and_render_for_order(
    state: &SharedState,
    ctx: &DeliveryContext,
    product_template: &str,
    product_info_note: &str,
    product_image_url: &str,
    template_override: Option<&str>,
    info_note_override: Option<&str>,
    image_url_override: Option<&str>,
) -> (String, Option<String>, String) {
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
    (primary_html, secondary_html, eff_img)
}

async fn send_rendered_bubbles_to_chat(
    state: &SharedState,
    chat_id: ChatId,
    primary_html: &str,
    secondary_html: Option<&str>,
    eff_img: &str,
    extract_link: Option<&str>,
) -> bool {
    let mut msg1 = state
        .bot
        .send_message(chat_id, primary_html.to_string())
        .parse_mode(ParseMode::Html);

    if let Some(link) = extract_link {
        if let Ok(parsed_url) = Url::parse(link) {
            msg1 = msg1.reply_markup(InlineKeyboardMarkup::new(vec![vec![
                InlineKeyboardButton::url("🔗 Mở link ưu đãi ngay", parsed_url),
            ]]));
        }
    }

    let sent_primary = msg1.await.is_ok();

    if !eff_img.is_empty() {
        match secondary_html {
            Some(sec) if sec.chars().count() <= 950 => {
                if !send_photo_helper(state, chat_id, eff_img, Some(sec)).await {
                    let _ = state
                        .bot
                        .send_message(chat_id, sec.to_string())
                        .parse_mode(ParseMode::Html)
                        .await;
                }
            }
            Some(sec) => {
                let _ = send_photo_helper(state, chat_id, eff_img, None).await;
                let _ = state
                    .bot
                    .send_message(chat_id, sec.to_string())
                    .parse_mode(ParseMode::Html)
                    .await;
            }
            None => {
                let _ = send_photo_helper(state, chat_id, eff_img, None).await;
            }
        }
    } else if let Some(sec) = secondary_html {
        let _ = state
            .bot
            .send_message(chat_id, sec.to_string())
            .parse_mode(ParseMode::Html)
            .await;
    }

    sent_primary
}

/// Send formatted 1-2 bubble Telegram delivery (+ optional image attachment) to customer.
/// Guarantees automatic fallback to text if image sending fails or caption exceeds Telegram's 1024-char limit.
#[allow(clippy::too_many_arguments)]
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

    let (primary_html, secondary_html, eff_img) = resolve_and_render_for_order(
        state,
        ctx,
        product_template,
        product_info_note,
        product_image_url,
        template_override,
        info_note_override,
        image_url_override,
    )
    .await;

    send_rendered_bubbles_to_chat(
        state,
        ChatId(telegram_id),
        &primary_html,
        secondary_html.as_deref(),
        &eff_img,
        ctx.extract_link.as_deref(),
    )
    .await
}

/// Send formatted Telegram delivery to customer AND simultaneously send an identical mirror copy
/// (+ delivery status header) to `ADMIN_TELEGRAM_ID` so Admin can see exactly what the customer received.
#[allow(clippy::too_many_arguments)]
pub async fn send_formatted_delivery_with_admin_copy(
    state: &SharedState,
    customer_telegram_id: Option<i64>,
    customer_label: &str,
    ctx: &DeliveryContext,
    product_template: &str,
    product_info_note: &str,
    product_image_url: &str,
    template_override: Option<&str>,
    info_note_override: Option<&str>,
    image_url_override: Option<&str>,
) -> DeliveryReceipt {
    let (primary_html, secondary_html, eff_img) = resolve_and_render_for_order(
        state,
        ctx,
        product_template,
        product_info_note,
        product_image_url,
        template_override,
        info_note_override,
        image_url_override,
    )
    .await;

    let valid_customer_tg = customer_telegram_id.filter(|&id| id > 0);
    let sent_to_customer = if let Some(tg_id) = valid_customer_tg {
        send_rendered_bubbles_to_chat(
            state,
            ChatId(tg_id),
            &primary_html,
            secondary_html.as_deref(),
            &eff_img,
            ctx.extract_link.as_deref(),
        )
        .await
    } else {
        false
    };

    let sent_to_admin = if let Some(admin_id) = state.config.admin_telegram_id {
        let is_same_as_admin = valid_customer_tg == Some(admin_id);
        let header_html = build_admin_mirror_header(
            &ctx.order_code,
            &ctx.product_name,
            ctx.quantity,
            customer_label,
            valid_customer_tg,
            sent_to_customer,
            is_same_as_admin,
        );
        let header_ok = state
            .bot
            .send_message(ChatId(admin_id), header_html)
            .parse_mode(ParseMode::Html)
            .await
            .is_ok();

        let mirror_ok = if is_same_as_admin && sent_to_customer {
            true
        } else {
            send_rendered_bubbles_to_chat(
                state,
                ChatId(admin_id),
                &primary_html,
                secondary_html.as_deref(),
                &eff_img,
                ctx.extract_link.as_deref(),
            )
            .await
        };
        header_ok && mirror_ok
    } else {
        false
    };

    DeliveryReceipt {
        sent_to_customer,
        sent_to_admin,
    }
}

/// Format an arbitrary direct message (optional title + body) into Telegram-safe HTML
/// with proper escaping and `@support` handle linkification.
pub fn format_direct_message_html(
    title: Option<&str>,
    content: &str,
    support_handle: &str,
) -> String {
    let clean_title = title.map(str::trim).filter(|s| !s.is_empty());
    let clean_body = content.trim();
    let body_html = if clean_body.is_empty() {
        String::new()
    } else {
        messages::format_safe_telegram_html(clean_body, support_handle)
    };

    match clean_title {
        Some(t) => {
            let title_html = messages::format_safe_telegram_html(t, support_handle);
            if body_html.is_empty() {
                format!("<b>{title_html}</b>")
            } else {
                format!(
                    "<b>{title_html}</b>\n\
                     ────────────────────\n\n\
                     {body_html}"
                )
            }
        }
        None => body_html,
    }
}

/// Send a direct message (text and/or photo from `media_assets` or URL) to a specific Telegram chat.
/// Respects Telegram's 1024-char photo caption limit and falls back gracefully if photo upload fails.
pub async fn send_direct_telegram_message(
    state: &SharedState,
    chat_id: ChatId,
    html_body: &str,
    image_url: Option<&str>,
) -> bool {
    let img = image_url.map(str::trim).filter(|s| !s.is_empty());
    if let Some(url) = img {
        if html_body.is_empty() {
            return send_photo_helper(state, chat_id, url, None).await;
        }
        if html_body.chars().count() <= 950 {
            if send_photo_helper(state, chat_id, url, Some(html_body)).await {
                return true;
            }
            return state
                .bot
                .send_message(chat_id, html_body.to_string())
                .parse_mode(ParseMode::Html)
                .await
                .is_ok();
        }
        let photo_ok = send_photo_helper(state, chat_id, url, None).await;
        let text_ok = state
            .bot
            .send_message(chat_id, html_body.to_string())
            .parse_mode(ParseMode::Html)
            .await
            .is_ok();
        return text_ok || photo_ok;
    }

    if html_body.is_empty() {
        return false;
    }

    state
        .bot
        .send_message(chat_id, html_body.to_string())
        .parse_mode(ParseMode::Html)
        .await
        .is_ok()
}

/// Build clean plain text for raw (non-templated) delivery mode from items + optional admin note.
pub fn build_raw_delivery_text(items: &[String], admin_note: Option<&str>) -> String {
    let clean_items: Vec<&str> = items
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let clean_note = admin_note.map(str::trim).filter(|s| !s.is_empty());

    let joined_items = clean_items.join("\n");
    match (joined_items.is_empty(), clean_note) {
        (true, Some(note)) => note.to_string(),
        (true, None) => String::new(),
        (false, Some(note)) if note != joined_items => format!("{joined_items}\n\n{note}"),
        (false, _) => joined_items,
    }
}

/// Send raw/direct text (+ optional image) to customer WITHOUT wrapping in delivery format templates
/// or sending Message 2, while still mirroring an audit copy to `ADMIN_TELEGRAM_ID`.
#[allow(clippy::too_many_arguments)]
pub async fn send_raw_delivery_with_admin_copy(
    state: &SharedState,
    customer_telegram_id: Option<i64>,
    customer_label: &str,
    order_code: &str,
    product_name: &str,
    quantity: i32,
    raw_text: &str,
    image_url: Option<&str>,
    support_handle: &str,
) -> DeliveryReceipt {
    let html_body = format_direct_message_html(None, raw_text, support_handle);
    let img_opt = image_url.map(str::trim).filter(|s| !s.is_empty());

    let valid_customer_tg = customer_telegram_id.filter(|&id| id > 0);
    let sent_to_customer = if let Some(tg_id) = valid_customer_tg {
        send_direct_telegram_message(state, ChatId(tg_id), &html_body, img_opt).await
    } else {
        false
    };

    let sent_to_admin = if let Some(admin_id) = state.config.admin_telegram_id {
        let is_same_as_admin = valid_customer_tg == Some(admin_id);
        let header_html = build_admin_mirror_header(
            order_code,
            product_name,
            quantity,
            customer_label,
            valid_customer_tg,
            sent_to_customer,
            is_same_as_admin,
        );
        let header_ok = state
            .bot
            .send_message(ChatId(admin_id), header_html)
            .parse_mode(ParseMode::Html)
            .await
            .is_ok();

        let mirror_ok = if is_same_as_admin && sent_to_customer {
            true
        } else {
            send_direct_telegram_message(state, ChatId(admin_id), &html_body, img_opt).await
        };
        header_ok && mirror_ok
    } else {
        false
    };

    DeliveryReceipt {
        sent_to_customer,
        sent_to_admin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_raw_delivery_text_variants() {
        assert_eq!(
            build_raw_delivery_text(&["KEY-1".into(), "KEY-2".into()], None),
            "KEY-1\nKEY-2"
        );
        assert_eq!(
            build_raw_delivery_text(&[], Some("Đã nâng xong gmail của bạn")),
            "Đã nâng xong gmail của bạn"
        );
        assert_eq!(
            build_raw_delivery_text(&["KEY-1".into()], Some("Bảo hành 24h")),
            "KEY-1\n\nBảo hành 24h"
        );
        assert_eq!(
            build_raw_delivery_text(&["KEY-1".into()], Some("KEY-1")),
            "KEY-1"
        );
        assert_eq!(build_raw_delivery_text(&[], Some("   ")), "");
    }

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

    #[test]
    fn test_build_admin_mirror_header_variants() {
        let ok_hdr = build_admin_mirror_header(
            "SPAE063C74",
            "CDK Gemini <Pro>",
            2,
            "Nguyen <Van>",
            Some(987654321),
            true,
            false,
        );
        assert!(ok_hdr.contains("<code>SPAE063C74</code>"));
        assert!(ok_hdr.contains("CDK Gemini &lt;Pro&gt;"));
        assert!(ok_hdr.contains("Nguyen &lt;Van&gt;"));
        assert!(ok_hdr.contains("TG ID: <code>987654321</code>"));
        assert!(ok_hdr.contains("x2"));
        assert!(ok_hdr.contains("Đã gửi Telegram cho khách thành công"));
        assert!(ok_hdr.contains("Nội dung thực tế khách nhận được ở ngay bên dưới"));

        let fail_hdr = build_admin_mirror_header(
            "ORD1",
            "Plan A",
            1,
            "Khach A",
            Some(123),
            false,
            false,
        );
        assert!(fail_hdr.contains("Chưa gửi được tới khách"));

        let web_hdr = build_admin_mirror_header(
            "ORD2",
            "Plan B",
            1,
            "Khach Web",
            None,
            false,
            false,
        );
        assert!(web_hdr.contains("Khách Web — chưa liên kết Telegram"));
        assert!(web_hdr.contains("Khách đặt qua Web"));

        let self_hdr = build_admin_mirror_header(
            "ORD3",
            "Plan C",
            1,
            "Admin",
            Some(555),
            true,
            true,
        );
        assert!(self_hdr.contains("trùng với Admin nên tin nhắn thực tế đã hiển thị ngay phía trên"));
    }

    #[test]
    fn test_format_direct_message_html_escapes_and_linkifies() {
        let with_title = format_direct_message_html(
            Some("Thông báo <đặc biệt>"),
            "Chào bạn, đơn của bạn cần check @other_bot.\nLiên hệ @kim12ad nhé!",
            "@kim12ad",
        );
        assert!(with_title.contains("<b>Thông báo &lt;đặc biệt&gt;</b>"));
        assert!(with_title.contains("<a href=\"https://t.me/kim12ad\">@kim12ad</a>"));
        assert!(!with_title.contains("other_bot"));

        let no_title = format_direct_message_html(None, "Nội dung riêng tư <OK>", "@kim12ad");
        assert!(!no_title.contains("<b>"));
        assert!(no_title.contains("Nội dung riêng tư &lt;OK&gt;"));

        let title_only = format_direct_message_html(Some("Gửi ảnh"), "   ", "@kim12ad");
        assert_eq!(title_only, "<b>Gửi ảnh</b>");
    }
}
