use std::collections::HashMap;

use teloxide::{prelude::*, types::ParseMode};
use uuid::Uuid;

use crate::{
    bot::{
        commands::{
            handle_show_partner_shop, handle_show_plans, send_home_menu, send_vietqr_deposit_photo,
        },
        keyboards, messages,
    },
    domain::{
        activation_order::{describe_requested_fields_vi, parse_input_request_fields},
        partner_shop::PartnerProduct,
        wallet::format_vnd,
    },
    repo::{activation_repo, partner_repo, plan_repo, settings_repo, user_repo, wallet_repo},
    services::{partner_shop_service, payos_service::CheckPaymentStatus},
    state::SharedState,
};

struct CategoryBucket {
    sort: i32,
    emoji: String,
    name: String,
    products: Vec<PartnerProduct>,
}

fn group_products_by_category(products: Vec<PartnerProduct>) -> Vec<CategoryBucket> {
    let mut map: HashMap<String, CategoryBucket> = HashMap::new();
    for p in products {
        let raw_cat = p
            .category_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("SẢN PHẨM KHÁC");
        let key = raw_cat.to_uppercase();
        let em = partner_shop_service::resolve_category_emoji(raw_cat, p.category_emoji.as_deref());
        let entry = map.entry(key).or_insert_with(|| CategoryBucket {
            sort: p.category_sort,
            emoji: em,
            name: raw_cat.to_string(),
            products: Vec::new(),
        });
        if p.category_sort < entry.sort {
            entry.sort = p.category_sort;
        }
        entry.products.push(p);
    }
    let mut buckets: Vec<CategoryBucket> = map.into_values().collect();
    buckets.sort_by(|a, b| a.sort.cmp(&b.sort).then_with(|| a.name.cmp(&b.name)));
    buckets
}

pub async fn handle_callback(
    bot: Bot,
    q: CallbackQuery,
    state: SharedState,
) -> ResponseResult<()> {
    let _ = bot.answer_callback_query(&q.id).await;

    let Some(data) = q.data.as_deref() else {
        return Ok(());
    };
    let Some(msg) = q.message.as_ref() else {
        return Ok(());
    };
    let chat_id = msg.chat().id;
    let telegram_id = q.from.id.0 as i64;

    if data == "back:home" {
        state.awaiting_deposit_amount.write().await.remove(&telegram_id);
        state.awaiting_partner_email.write().await.remove(&telegram_id);
        send_home_menu(&bot, chat_id, telegram_id, &q.from.first_name, &state).await?;
        return Ok(());
    }

    if data == "back:plans" {
        state.awaiting_deposit_amount.write().await.remove(&telegram_id);
        state.awaiting_partner_email.write().await.remove(&telegram_id);
        handle_show_plans(&bot, chat_id, &state).await?;
        return Ok(());
    }

    if data == "pshop:list" {
        state.awaiting_deposit_amount.write().await.remove(&telegram_id);
        state.awaiting_partner_email.write().await.remove(&telegram_id);
        handle_show_partner_shop(&bot, chat_id, &state).await?;
        return Ok(());
    }

    if data == "srv:1" {
        state.awaiting_deposit_amount.write().await.remove(&telegram_id);
        state.awaiting_partner_email.write().await.remove(&telegram_id);
        let settings = settings_repo::get_settings(&state.pool).await.ok();
        if settings.as_ref().map(|s| !s.server1_visible).unwrap_or(false) {
            bot.send_message(chat_id, "🔧 Server này hiện đang tạm đóng hoặc bảo trì.")
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            return Ok(());
        }
        let plans = plan_repo::list_active_plans(&state.pool).await.unwrap_or_default();
        if plans.is_empty() {
            bot.send_message(chat_id, "Hiện chưa có sản phẩm nào ở Server này.")
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            return Ok(());
        }
        let srv_label = settings
            .map(|s| s.server1_label)
            .unwrap_or_else(|| "Server 1".to_string());
        bot.send_message(
            chat_id,
            format!(
                "⚡ <b>{} — DANH SÁCH SẢN PHẨM</b>\n👇 Chọn sản phẩm bạn muốn xem chi tiết:",
                messages::escape_html(&srv_label)
            ),
        )
        .parse_mode(ParseMode::Html)
        .reply_markup(keyboards::server1_plans_keyboard(&plans))
        .await?;
        return Ok(());
    }

    if data == "srv:2" || data == "srv:3" {
        state.awaiting_deposit_amount.write().await.remove(&telegram_id);
        state.awaiting_partner_email.write().await.remove(&telegram_id);
        let is_s2 = data == "srv:2";
        let provider_code = if is_s2 { "altivox" } else { "partner_v1" };
        let provider_short = if is_s2 { "s2" } else { "s3" };

        let settings = settings_repo::get_settings(&state.pool).await.ok();
        let is_visible = settings
            .as_ref()
            .map(|s| if is_s2 { s.server2_visible } else { s.server3_visible })
            .unwrap_or(true);
        let srv_label = settings
            .as_ref()
            .map(|s| {
                if is_s2 {
                    s.server2_label.clone()
                } else {
                    s.server3_label.clone()
                }
            })
            .unwrap_or_else(|| if is_s2 { "Server 2".into() } else { "Server 3".into() });

        if !is_visible {
            bot.send_message(
                chat_id,
                format!("🔧 <b>{}</b> hiện đang tạm đóng hoặc bảo trì.", messages::escape_html(&srv_label)),
            )
            .parse_mode(ParseMode::Html)
            .reply_markup(keyboards::back_to_home_keyboard())
            .await?;
            return Ok(());
        }

        let products = partner_repo::list_active_products_by_provider(&state.pool, provider_code)
            .await
            .unwrap_or_default();
        if products.is_empty() {
            bot.send_message(chat_id, "Hiện chưa có sản phẩm nào trong Server này.")
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            return Ok(());
        }

        let buckets = group_products_by_category(products);
        let cat_buttons: Vec<(String, String)> = buckets
            .iter()
            .map(|b| (b.emoji.clone(), b.name.clone()))
            .collect();

        bot.send_message(
            chat_id,
            format!(
                "🛍️ <b>{} — DANH MỤC SẢN PHẨM</b>\n👇 Bấm chọn danh mục bạn muốn mua:",
                messages::escape_html(&srv_label)
            ),
        )
        .parse_mode(ParseMode::Html)
        .reply_markup(keyboards::partner_categories_grid_keyboard(
            provider_short,
            &cat_buttons,
        ))
        .await?;
        return Ok(());
    }

    if let Some(rest) = data.strip_prefix("pcat:") {
        state.awaiting_deposit_amount.write().await.remove(&telegram_id);
        state.awaiting_partner_email.write().await.remove(&telegram_id);
        let mut parts = rest.split(':');
        let (Some(p_short), Some(idx_str), Some(page_str)) =
            (parts.next(), parts.next(), parts.next())
        else {
            return Ok(());
        };
        let (Ok(cat_idx), Ok(page)) = (idx_str.parse::<usize>(), page_str.parse::<usize>()) else {
            return Ok(());
        };
        let is_s2 = p_short == "s2";
        let provider_code = if is_s2 { "altivox" } else { "partner_v1" };
        let settings = settings_repo::get_settings(&state.pool).await.ok();
        let is_visible = settings
            .as_ref()
            .map(|s| if is_s2 { s.server2_visible } else { s.server3_visible })
            .unwrap_or(true);
        if !is_visible {
            bot.send_message(chat_id, "🔧 Server này hiện đang tạm đóng hoặc bảo trì.")
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            return Ok(());
        }

        let products = partner_repo::list_active_products_by_provider(&state.pool, provider_code)
            .await
            .unwrap_or_default();
        let buckets = group_products_by_category(products);
        let Some(bucket) = buckets.get(cat_idx) else {
            bot.send_message(chat_id, "⚠️ Danh mục không còn tồn tại.")
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            return Ok(());
        };

        let in_stock_count = bucket.products.iter().filter(|p| p.stock > 0).count();
        bot.send_message(
            chat_id,
            format!(
                "{} <b>{}</b> ({} sản phẩm • <b>{}</b> còn hàng)\n👇 Chọn sản phẩm để xem chi tiết &amp; giá:",
                bucket.emoji,
                messages::escape_html(&bucket.name),
                bucket.products.len(),
                in_stock_count
            ),
        )
        .parse_mode(ParseMode::Html)
        .reply_markup(keyboards::partner_category_products_keyboard(
            p_short,
            cat_idx,
            &bucket.products,
            page,
        ))
        .await?;
        return Ok(());
    }

    if let Some(pid_str) = data.strip_prefix("pprod:") {
        state.awaiting_partner_email.write().await.remove(&telegram_id);
        if let Ok(product_id) = Uuid::parse_str(pid_str) {
            if let Ok(Some(product)) = partner_repo::find_product_by_id(&state.pool, product_id).await {
                let settings = settings_repo::get_settings(&state.pool).await.ok();
                let is_s2 = product.provider_code == "altivox";
                let server_visible = settings
                    .as_ref()
                    .map(|s| if is_s2 { s.server2_visible } else { s.server3_visible })
                    .unwrap_or(true);
                if !server_visible {
                    bot.send_message(chat_id, "🔧 Server này hiện đang tạm đóng hoặc bảo trì.")
                        .reply_markup(keyboards::back_to_home_keyboard())
                        .await?;
                    return Ok(());
                }
                let support_handle = settings
                    .map(|s| s.support_handle)
                    .unwrap_or_else(|| state.config.support_handle.clone());
                let card = messages::partner_product_card(&product, &support_handle);
                bot.send_message(chat_id, card)
                    .parse_mode(ParseMode::Html)
                    .reply_markup(keyboards::partner_product_detail_keyboard(&product))
                    .await?;
            } else {
                bot.send_message(chat_id, "⚠️ Sản phẩm này không còn tồn tại.")
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;
            }
        }
        return Ok(());
    }

    if let Some(rest) = data.strip_prefix("pbuy:") {
        let mut parts = rest.split(':');
        let (Some(pid_str), Some(qty_str)) = (parts.next(), parts.next()) else {
            return Ok(());
        };
        let (Ok(product_id), Ok(qty)) = (Uuid::parse_str(pid_str), qty_str.parse::<i32>()) else {
            return Ok(());
        };
        let Ok(Some(product)) = partner_repo::find_product_by_id(&state.pool, product_id).await else {
            bot.send_message(chat_id, "⚠️ Sản phẩm không còn tồn tại.")
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            return Ok(());
        };

        let settings = settings_repo::get_settings(&state.pool).await.ok();
        let is_s2 = product.provider_code == "altivox";
        let server_visible = settings
            .as_ref()
            .map(|s| if is_s2 { s.server2_visible } else { s.server3_visible })
            .unwrap_or(true);
        if !server_visible {
            bot.send_message(chat_id, "🔧 Server này hiện đang tạm đóng hoặc bảo trì.")
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            return Ok(());
        }

        if product.is_maintenance {
            let text = messages::partner_product_maintenance_message(&product);
            bot.send_message(chat_id, text)
                .parse_mode(ParseMode::Html)
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            return Ok(());
        }

        if product.stock < qty {
            bot.send_message(
                chat_id,
                format!(
                    "❌ Sản phẩm này hiện chỉ còn <b>{}</b> trong kho, không đủ số lượng {} bạn chọn.",
                    product.stock, qty
                ),
            )
            .parse_mode(ParseMode::Html)
            .reply_markup(keyboards::back_to_home_keyboard())
            .await?;
            return Ok(());
        }

        let Ok(Some(user)) = user_repo::find_by_telegram_id(&state.pool, telegram_id).await else {
            bot.send_message(chat_id, "⚠️ Vui lòng bấm /start trước để khởi tạo ví.")
                .await?;
            return Ok(());
        };

        let total_price = product.sell_price_vnd.saturating_mul(i64::from(qty));
        let balance = wallet_repo::get_by_user_id(&state.pool, user.id)
            .await
            .map(|w| w.balance_vnd)
            .unwrap_or(0);

        if balance < total_price {
            let missing = total_price - balance;
            let min_deposit = settings.as_ref().map(|s| s.min_deposit_vnd).unwrap_or(10_000);
            let quick_amounts = settings
                .as_ref()
                .map(|s| s.parsed_quick_amounts())
                .unwrap_or_else(|| vec![40_000, 80_000, 150_000, 300_000]);
            let text = format!(
                "⚠️ <b>Số dư ví chưa đủ để mua hàng!</b>\n\n\
                 • Sản phẩm: <b>{}</b> x{qty}\n\
                 • Tổng tiền: <b>{} đ</b>\n\
                 • Số dư hiện có: <b>{} đ</b>\n\
                 • Còn thiếu: <b>{} đ</b>\n\n\
                 👇 Bấm nút bên dưới để tạo mã QR chuyển khoản (VietQR):",
                messages::escape_html(&product.name),
                format_vnd(total_price),
                format_vnd(balance),
                format_vnd(missing),
            );
            bot.send_message(chat_id, text)
                .parse_mode(ParseMode::Html)
                .reply_markup(keyboards::payos_amount_keyboard(
                    Some(missing),
                    min_deposit,
                    &quick_amounts,
                ))
                .await?;
            return Ok(());
        }

        if product.form_mode != "none" && product.form_timing != "after_buy" {
            state
                .awaiting_partner_email
                .write()
                .await
                .insert(telegram_id, (product_id, qty));
            let custom_note_line = if product.custom_field_label.trim().is_empty() {
                String::new()
            } else {
                format!(
                    "\n📌 Ghi chú yêu cầu: <i>{}</i>\n",
                    messages::escape_html(product.custom_field_label.trim())
                )
            };
            let prompt = match product.form_mode.as_str() {
                "email_only" => {
                    let line_hint = if qty > 1 {
                        format!("(Gửi <b>{qty} địa chỉ email</b>, mỗi email 1 dòng)")
                    } else {
                        "(Ví dụ: <code>tenban@gmail.com</code>)".to_string()
                    };
                    format!(
                        "📧 <b>Sản phẩm nâng cấp trực tiếp qua Email</b>\n\n\
                         • Sản phẩm: <b>{}</b> x{qty}\n\
                         • Số tiền thanh toán: <b>{} đ</b>\n\
                         • Số dư ví hiện tại: <b>{} đ</b>{}\n\
                         👇 Vui lòng <b>nhập địa chỉ Email</b> muốn kích hoạt gửi ngay tại đây {}:",
                        messages::escape_html(&product.name),
                        format_vnd(total_price),
                        format_vnd(balance),
                        custom_note_line,
                        line_hint,
                    )
                }
                "mail_pass_2fa" => format!(
                    "🔐 <b>Sản phẩm yêu cầu thông tin tài khoản để nâng cấp</b>\n\n\
                     • Sản phẩm: <b>{}</b> x{qty}\n\
                     • Số tiền thanh toán: <b>{} đ</b>\n\
                     • Số dư ví hiện tại: <b>{} đ</b>{}\n\
                     👇 Vui lòng gửi <b>1 tin nhắn đúng định dạng</b>:\n\
                     <code>email@gmail.com | matkhau | ma_2fa_32_ky_tu</code>\n\
                     <i>(Nếu tài khoản chưa bật 2FA, gửi: <code>email@gmail.com | matkhau</code>. Dữ liệu được mã hóa AES-256-GCM bảo mật.)</i>",
                    messages::escape_html(&product.name),
                    format_vnd(total_price),
                    format_vnd(balance),
                    custom_note_line,
                ),
                _ => {
                    let ask = if product.custom_field_label.trim().is_empty() {
                        "Vui lòng nhập đầy đủ thông tin / ID / Link / Ghi chú cần nâng cấp".to_string()
                    } else {
                        messages::escape_html(product.custom_field_label.trim())
                    };
                    format!(
                        "📝 <b>Sản phẩm yêu cầu điền thông tin trước khi nâng cấp</b>\n\n\
                         • Sản phẩm: <b>{}</b> x{qty}\n\
                         • Số tiền thanh toán: <b>{} đ</b>\n\
                         • Số dư ví hiện tại: <b>{} đ</b>\n\n\
                         👇 <b>{ask}:</b>",
                        messages::escape_html(&product.name),
                        format_vnd(total_price),
                        format_vnd(balance),
                    )
                }
            };
            bot.send_message(chat_id, prompt)
                .parse_mode(ParseMode::Html)
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            return Ok(());
        }

        let _ = bot
            .send_message(chat_id, "⏳ Đang xử lý đơn hàng, vui lòng đợi vài giây...")
            .await;

        let support_handle = settings
            .as_ref()
            .map(|s| s.support_handle.as_str())
            .unwrap_or(state.config.support_handle.as_str());
        let support_link = messages::render_support_link_html(support_handle);

        match partner_shop_service::purchase_partner_product(&state, user, product_id, qty, None, None).await {
            Ok(outcome) => {
                if outcome.order.awaiting_customer_input {
                    state
                        .awaiting_partner_order_input
                        .write()
                        .await
                        .insert(telegram_id, (outcome.order.id, product_id));
                    let custom_note_line = if product.custom_field_label.trim().is_empty() {
                        String::new()
                    } else {
                        format!(
                            "\n📌 Ghi chú yêu cầu: <i>{}</i>",
                            messages::escape_html(product.custom_field_label.trim())
                        )
                    };
                    let ask_block = match product.form_mode.as_str() {
                        "email_only" => "👇 Vui lòng <b>gửi địa chỉ Email</b> cần kích hoạt ngay tại đây (VD: <code>tenban@gmail.com</code>):".to_string(),
                        "mail_pass_2fa" => "👇 Vui lòng gửi <b>thông tin tài khoản</b> đúng mẫu:\n<code>email@gmail.com | matkhau | ma_2fa_32_ky_tu</code>\n<i>(Nếu chưa bật 2FA gửi: <code>email@gmail.com | matkhau</code>)</i>".to_string(),
                        _ => {
                            let lbl = if product.custom_field_label.trim().is_empty() {
                                "Vui lòng nhập đầy đủ thông tin / ID / Link / Ghi chú".to_string()
                            } else {
                                messages::escape_html(product.custom_field_label.trim())
                            };
                            format!("👇 <b>{lbl}:</b>")
                        }
                    };
                    let text = format!(
                        "✅ <b>ĐÃ THANH TOÁN ĐƠN HÀNG #<code>{}</code>!</b>\n\n\
                         • Sản phẩm: <b>{}</b> x{}\n\
                         • Đã thanh toán: <b>{} đ</b>\n\
                         • Số dư còn lại: <b>{} đ</b>{}\n\n\
                         {}",
                        outcome.order.order_code,
                        messages::escape_html(&outcome.order.product_name),
                        outcome.order.quantity,
                        format_vnd(outcome.order.total_sell_price_vnd),
                        format_vnd(outcome.remaining_balance_vnd),
                        custom_note_line,
                        ask_block,
                    );
                    bot.send_message(chat_id, text)
                        .parse_mode(ParseMode::Html)
                        .reply_markup(keyboards::back_to_home_keyboard())
                        .await?;
                } else if outcome.is_pending_manual {
                    let text = format!(
                        "⏳ <b>ĐẶT ĐƠN HÀNG THÀNH CÔNG!</b>\n\n\
                         • Mã đơn: <code>{}</code>\n\
                         • Sản phẩm: <b>{}</b> x{}\n\
                         • Đã thanh toán: <b>{} đ</b>\n\
                         • Số dư còn lại: <b>{} đ</b>\n\n\
                         📌 Đơn hàng đã được chuyển cho quản trị viên xử lý. Bạn sẽ nhận được thông báo ngay khi hoàn tất!\n\
                         🛟 Hỗ trợ: {}",
                        outcome.order.order_code,
                        messages::escape_html(&outcome.order.product_name),
                        outcome.order.quantity,
                        format_vnd(outcome.order.total_sell_price_vnd),
                        format_vnd(outcome.remaining_balance_vnd),
                        support_link,
                    );
                    bot.send_message(chat_id, text)
                        .parse_mode(ParseMode::Html)
                        .reply_markup(keyboards::back_to_home_keyboard())
                        .await?;
                } else {
                    let d_ctx = crate::services::delivery_service::DeliveryContext {
                        order_code: outcome.order.order_code.clone(),
                        product_name: outcome.order.product_name.clone(),
                        quantity: outcome.order.quantity,
                        price_vnd: outcome.order.total_sell_price_vnd,
                        items: outcome.items.clone(),
                        admin_note: None,
                        extract_link: None,
                        support_handle: support_handle.to_string(),
                    };
                    let sent = crate::services::delivery_service::send_formatted_delivery_to_telegram(
                        &state,
                        telegram_id,
                        &d_ctx,
                        &product.delivery_template,
                        &product.delivery_info_note,
                        &product.delivery_image_url,
                        None,
                        None,
                        None,
                    )
                    .await;
                    if !sent {
                        bot.send_message(chat_id, "❌ Không thể gửi tin nhắn bàn giao, vui lòng kiểm tra trong Lịch sử đơn hàng.")
                            .reply_markup(keyboards::back_to_home_keyboard())
                            .await?;
                    }
                }
            }
            Err(err) => {
                bot.send_message(chat_id, format!("❌ {err}"))
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;
            }
        }
        return Ok(());
    }

    if data == "payos_custom" {
        let min_deposit = settings_repo::get_settings(&state.pool)
            .await
            .map(|s| s.min_deposit_vnd)
            .unwrap_or(10_000);
        state.awaiting_deposit_amount.write().await.insert(telegram_id);

        let text = format!(
            "✏️ <b>Nhập số tiền bạn muốn nạp (VND)</b>\n\n\
             • Số tiền nạp tối thiểu: <b>{} đ</b>\n\
             • Ví dụ: gõ <code>50000</code> hoặc <code>120000</code> rồi gửi ngay tại đây!\n\
             • Hệ thống sẽ lập tức tạo <b>mã QR VietQR</b> tương ứng cho bạn.",
            format_vnd(min_deposit)
        );
        bot.send_message(chat_id, text)
            .parse_mode(ParseMode::Html)
            .reply_markup(keyboards::back_to_home_keyboard())
            .await?;
        return Ok(());
    }

    if let Some(plan_id_str) = data.strip_prefix("plan:") {
        state.awaiting_partner_email.write().await.remove(&telegram_id);
        if let Ok(plan_id) = Uuid::parse_str(plan_id_str) {
            let settings = settings_repo::get_settings(&state.pool).await.ok();
            if settings.as_ref().map(|s| !s.server1_visible).unwrap_or(false) {
                bot.send_message(chat_id, "🔧 Server này hiện đang tạm đóng hoặc bảo trì.")
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;
                return Ok(());
            }
            if let Ok(Some(plan)) = plan_repo::find_by_id(&state.pool, plan_id).await {
                let guide_url = state.config.guide_url(Some(plan_id_str));
                let support_handle = settings
                    .map(|s| s.support_handle)
                    .unwrap_or_else(|| state.config.support_handle.clone());
                let card = messages::gemini_plan_card(&plan, &guide_url, &support_handle);
                bot.send_message(chat_id, card)
                    .parse_mode(ParseMode::Html)
                    .reply_markup(keyboards::plan_detail_keyboard(
                        plan_id_str,
                        &guide_url,
                        &plan.form_mode,
                    ))
                    .await?;
            }
        }
        return Ok(());
    }

    if let Some(plan_id_str) = data.strip_prefix("chk_act:") {
        let Ok(plan_id) = Uuid::parse_str(plan_id_str) else {
            return Ok(());
        };
        let Ok(Some(plan)) = plan_repo::find_by_id(&state.pool, plan_id).await else {
            bot.send_message(chat_id, "⚠️ Gói dịch vụ không còn tồn tại.")
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            return Ok(());
        };

        if plan.is_maintenance {
            let text = messages::plan_maintenance_message(&plan);
            bot.send_message(chat_id, text)
                .parse_mode(ParseMode::Html)
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            return Ok(());
        }

        if plan.available_stock <= 0 {
            bot.send_message(
                chat_id,
                "❌ Gói này hiện đang tạm hết tồn kho, vui lòng quay lại sau.",
            )
            .reply_markup(keyboards::back_to_home_keyboard())
            .await?;
            return Ok(());
        }

        let Ok(Some(user)) = user_repo::find_by_telegram_id(&state.pool, telegram_id).await else {
            bot.send_message(chat_id, "⚠️ Vui lòng bấm /start trước để khởi tạo ví.")
                .await?;
            return Ok(());
        };

        let balance = wallet_repo::get_by_user_id(&state.pool, user.id)
            .await
            .map(|w| w.balance_vnd)
            .unwrap_or(0);

        if balance < plan.price_vnd {
            let missing = plan.price_vnd - balance;
            let settings = settings_repo::get_settings(&state.pool).await.ok();
            let min_deposit = settings.as_ref().map(|s| s.min_deposit_vnd).unwrap_or(10_000);
            let quick_amounts = settings
                .as_ref()
                .map(|s| s.parsed_quick_amounts())
                .unwrap_or_else(|| vec![40_000, 80_000, 150_000, 300_000]);

            let text = format!(
                "⚠️ <b>Số dư ví chưa đủ để kích hoạt!</b>\n\n\
                 • Giá gói: <b>{} đ</b>\n\
                 • Số dư hiện có: <b>{} đ</b>\n\
                 • Còn thiếu: <b>{} đ</b>\n\
                 • Nạp tối thiểu mỗi lần: <b>{} đ</b>\n\n\
                 👇 Bấm nút bên dưới để tạo mã QR chuyển khoản (VietQR):",
                format_vnd(plan.price_vnd),
                format_vnd(balance),
                format_vnd(missing),
                format_vnd(min_deposit),
            );
            bot.send_message(chat_id, text)
                .parse_mode(ParseMode::Html)
                .reply_markup(keyboards::payos_amount_keyboard(
                    Some(missing),
                    min_deposit,
                    &quick_amounts,
                ))
                .await?;
        } else if plan.form_mode == "none" || plan.form_timing == "after_buy" {
            let timing_note = if plan.form_mode == "none" {
                "• Sản phẩm này <b>không cần điền form</b>."
            } else {
                "• Chế độ: <b>Thanh toán trước</b> — ngay sau khi xác nhận, Bot sẽ yêu cầu bạn gửi thông tin."
            };
            let text = format!(
                "✅ <b>Số dư hợp lệ ({} đ)!</b>\n\n\
                 • Sản phẩm: <b>{}</b>\n\
                 • Giá thanh toán: <b>{} đ</b>\n\
                 {}\n\n\
                 👇 Bấm nút bên dưới để xác nhận thanh toán ngay:",
                format_vnd(balance),
                messages::escape_html(&plan.name),
                format_vnd(plan.price_vnd),
                timing_note,
            );
            bot.send_message(chat_id, text)
                .parse_mode(ParseMode::Html)
                .reply_markup(keyboards::direct_buy_confirm_keyboard(
                    plan_id_str,
                    plan.price_vnd,
                ))
                .await?;
        } else {
            let activate_url = state.config.activate_url(plan_id_str);
            let guide_url = state.config.guide_url(Some(plan_id_str));
            let prompt_line = match plan.form_mode.as_str() {
                "email_only" => "👇 Bấm nút <b>Mở form nhập Email</b> bên dưới để điền email và đặt đơn:",
                "custom_note" => "👇 Bấm nút <b>Mở form nhập thông tin</b> bên dưới để điền thông tin và đặt đơn:",
                _ => "👇 Bấm nút <b>Mở form điền Mail | Pass | 2FA</b> bên dưới để nhập thông tin kích hoạt:",
            };
            let text = format!(
                "✅ <b>Số dư hợp lệ ({} đ)!</b>\n\n\
                 Gói đã chọn: <b>{}</b> (Giá: <b>{} đ</b>)\n\
                 {}",
                format_vnd(balance),
                messages::escape_html(&plan.name),
                format_vnd(plan.price_vnd),
                prompt_line
            );
            bot.send_message(chat_id, text)
                .parse_mode(ParseMode::Html)
                .reply_markup(keyboards::open_activate_webapp_keyboard(
                    &activate_url,
                    &guide_url,
                    &plan.form_mode,
                ))
                .await?;
        }
        return Ok(());
    }

    if let Some(plan_id_str) = data.strip_prefix("buy_direct:") {
        let Ok(plan_id) = Uuid::parse_str(plan_id_str) else {
            return Ok(());
        };
        match state
            .activation_service
            .submit_activation_order(telegram_id, plan_id, "", "", "", None, None)
            .await
        {
            Ok(outcome) => {
                if outcome.order.awaiting_customer_input {
                    state
                        .awaiting_activation_order_input
                        .write()
                        .await
                        .insert(telegram_id, (outcome.order.id, plan_id));
                    let custom_lbl = outcome.plan.custom_field_label.trim();
                    let note_line = if custom_lbl.is_empty() {
                        String::new()
                    } else {
                        format!("\n📌 Ghi chú: <i>{}</i>", messages::escape_html(custom_lbl))
                    };
                    let ask = match outcome.plan.form_mode.as_str() {
                        "email_only" => "👇 Vui lòng <b>gửi địa chỉ Email</b> cần kích hoạt ngay tại đây (VD: <code>tenban@gmail.com</code>):".to_string(),
                        "mail_pass_2fa" => "👇 Vui lòng gửi <b>1 tin nhắn</b> theo định dạng:\n<code>email@gmail.com | matkhau | ma_2fa_32_ky_tu</code>\n<i>(Có thể thêm | backup1,backup2 nếu có)</i>".to_string(),
                        _ => {
                            let l = if custom_lbl.is_empty() {
                                "Vui lòng nhập đầy đủ thông tin yêu cầu cho đơn hàng".to_string()
                            } else {
                                messages::escape_html(custom_lbl)
                            };
                            format!("👇 <b>{l}:</b>")
                        }
                    };
                    let customer_msg = format!(
                        "✅ <b>Đã thanh toán đơn hàng #<code>{}</code>!</b>\n\n\
                         • Sản phẩm: <b>{}</b>\n\
                         • Đã thanh toán: <b>{} đ</b>\n\
                         • Số dư còn lại: <b>{} đ</b>{}\n\n\
                         {}",
                        outcome.order.order_code,
                        messages::escape_html(&outcome.plan.name),
                        format_vnd(outcome.order.price_paid_vnd),
                        format_vnd(outcome.remaining_balance_vnd),
                        note_line,
                        ask,
                    );
                    bot.send_message(chat_id, customer_msg)
                        .parse_mode(ParseMode::Html)
                        .reply_markup(keyboards::back_to_home_keyboard())
                        .await?;
                } else {
                    let customer_msg = format!(
                        "✅ <b>Đặt đơn hàng thành công!</b>\n\n\
                         • Mã đơn: <code>{}</code>\n\
                         • Sản phẩm: <b>{}</b>\n\
                         • Đã thanh toán: <b>{} đ</b>\n\
                         • Số dư còn lại: <b>{} đ</b>\n\n\
                         ⏳ Đơn hàng của bạn đã được tiếp nhận và gửi cho quản trị viên xử lý ngay!",
                        outcome.order.order_code,
                        messages::escape_html(&outcome.plan.name),
                        format_vnd(outcome.order.price_paid_vnd),
                        format_vnd(outcome.remaining_balance_vnd),
                    );
                    bot.send_message(chat_id, customer_msg)
                        .parse_mode(ParseMode::Html)
                        .reply_markup(keyboards::back_to_home_keyboard())
                        .await?;
                }

                if let Some(admin_id) = state.config.admin_telegram_id {
                    let status_desc = if outcome.order.awaiting_customer_input {
                        "⏳ Chờ khách gửi thông tin sau khi mua (<code>after_buy</code>)"
                    } else {
                        "📥 Trạng thái: <b>PENDING</b> (chờ Admin xử lý thủ công trên /admin)"
                    };
                    let admin_msg = format!(
                        "🔔 <b>ĐƠN MUA TRỰC TIẾP MỚI!</b>\n\
                         • Mã đơn: <code>{}</code>\n\
                         • Gói: <b>{}</b> ({} đ)\n\
                         • Khách: {} (ID: <code>{}</code>)\n\
                         {}",
                        outcome.order.order_code,
                        messages::escape_html(&outcome.plan.name),
                        format_vnd(outcome.order.price_paid_vnd),
                        messages::escape_html(&outcome.user.full_name),
                        outcome.user.telegram_id,
                        status_desc,
                    );
                    let _ = bot
                        .send_message(ChatId(admin_id), admin_msg)
                        .parse_mode(ParseMode::Html)
                        .await;
                }
            }
            Err(err) => {
                bot.send_message(chat_id, format!("❌ Không thể đặt đơn: {err}"))
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;
            }
        }
        return Ok(());
    }

    if let Some(amt_str) = data.strip_prefix("payos_amt:") {
        if let Ok(amount_vnd) = amt_str.parse::<i64>() {
            send_vietqr_deposit_photo(&bot, chat_id, telegram_id, amount_vnd, &state).await?;
        }
        return Ok(());
    }

    if let Some(code_str) = data.strip_prefix("payos_chk:") {
        let Ok(order_code) = code_str.parse::<i64>() else {
            return Ok(());
        };
        match state
            .payos_service
            .check_and_confirm_payment(order_code)
            .await
        {
            Ok(CheckPaymentStatus::PaidNow(outcome)) => {
                let bonus_note = outcome
                    .referral_reward
                    .as_ref()
                    .filter(|r| r.referred_bonus_vnd > 0)
                    .map(|r| {
                        format!(
                            "\n🎁 Thưởng chào mừng nạp lần đầu (qua link mời): <b>+{} đ</b>",
                            format_vnd(r.referred_bonus_vnd)
                        )
                    })
                    .unwrap_or_default();

                let text = format!(
                    "✅ <b>Xác nhận thanh toán thành công!</b>\n\n\
                     • Mã giao dịch: <code>{}</code>\n\
                     • Đã cộng vào ví: <b>+{} đ</b>{}\n\
                     • Số dư hiện tại: <b>{} đ</b>\n\n\
                     🚀 Bấm <b>🛍️ Sản phẩm</b> (hoặc /shop) để mua hàng ngay bây giờ!",
                    outcome.order_code,
                    format_vnd(outcome.amount_vnd),
                    bonus_note,
                    format_vnd(outcome.new_balance_vnd)
                );
                bot.send_message(chat_id, text)
                    .parse_mode(ParseMode::Html)
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;

                if let Some(ref_reward) = outcome.referral_reward {
                    let ref_msg = format!(
                        "🎉 <b>Bạn vừa nhận thưởng giới thiệu!</b>\n\n\
                         👤 <b>{}</b> vừa hoàn tất lần nạp tiền đầu tiên.\n\
                         💰 Đã cộng <b>+{} đ</b> vào ví của bạn!",
                        messages::escape_html(&ref_reward.referred_user_name),
                        format_vnd(ref_reward.reward_vnd),
                    );
                    let _ = bot
                        .send_message(ChatId(ref_reward.referrer_telegram_id), ref_msg)
                        .parse_mode(ParseMode::Html)
                        .await;
                }
            }
            Ok(CheckPaymentStatus::AlreadyPaid {
                order_code,
                amount_vnd,
            }) => {
                bot.send_message(
                    chat_id,
                    format!(
                        "✅ Giao dịch <code>{}</code> (<b>{} đ</b>) đã được cộng tiền vào ví trước đó rồi!",
                        order_code,
                        format_vnd(amount_vnd)
                    ),
                )
                .parse_mode(ParseMode::Html)
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            }
            Ok(CheckPaymentStatus::StillPending { order_code }) => {
                bot.send_message(
                    chat_id,
                    format!(
                        "⏳ Giao dịch <code>{}</code> hiện <b>chưa nhận được tiền</b>.\n\
                         Nếu bạn vừa chuyển khoản xong, vui lòng đợi 10–30 giây rồi bấm lại nút <b>✅ Tôi đã thanh toán</b> nhé!",
                        order_code
                    ),
                )
                .parse_mode(ParseMode::Html)
                .await?;
            }
            Ok(CheckPaymentStatus::Cancelled { order_code }) => {
                bot.send_message(
                    chat_id,
                    format!("❌ Giao dịch <code>{}</code> đã bị hủy hoặc hết hạn.", order_code),
                )
                .parse_mode(ParseMode::Html)
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            }
            Err(err) => {
                tracing::error!(error = ?err, "Error checking payment status");
                bot.send_message(chat_id, format!("⚠️ Chưa thể kiểm tra lúc này: {err}"))
                    .await?;
            }
        }
        return Ok(());
    }

    if let Some(code_str) = data.strip_prefix("payos_cancel:") {
        let Ok(order_code) = code_str.parse::<i64>() else {
            return Ok(());
        };
        let Ok(Some(user)) = user_repo::find_by_telegram_id(&state.pool, telegram_id).await else {
            return Ok(());
        };
        match state
            .payos_service
            .cancel_payment(order_code, user.id)
            .await
        {
            Ok(true) => {
                bot.send_message(
                    chat_id,
                    format!(
                        "❌ Đã hủy yêu cầu nạp tiền <code>{}</code> thành công.\n\
                         Bạn có thể chọn lại mức nạp khác bất cứ lúc nào!",
                        order_code
                    ),
                )
                .parse_mode(ParseMode::Html)
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            }
            Ok(false) => {
                bot.send_message(
                    chat_id,
                    format!(
                        "ℹ️ Giao dịch <code>{}</code> đã hoàn tất hoặc đã được hủy trước đó.",
                        order_code
                    ),
                )
                .parse_mode(ParseMode::Html)
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
            }
            Err(err) => {
                bot.send_message(chat_id, format!("⚠️ Không thể hủy giao dịch: {err}"))
                    .await?;
            }
        }
        return Ok(());
    }

    if let Some(rest) = data.strip_prefix("reqinp:") {
        let mut segs = rest.splitn(2, ':');
        let kind = segs.next().unwrap_or("");
        let Ok(order_id) = segs.next().unwrap_or("").parse::<Uuid>() else {
            return Ok(());
        };
        let Ok(Some(user)) = user_repo::find_by_telegram_id(&state.pool, telegram_id).await else {
            bot.send_message(chat_id, "⚠️ Vui lòng bấm /start trước để sử dụng.")
                .await?;
            return Ok(());
        };

        let sample_for_fields = |fields: &[String]| -> String {
            fields
                .iter()
                .map(|f| match f.as_str() {
                    "email" => "tenban@gmail.com",
                    "password" => "mat_khau",
                    "authenticator" => "ma_authenticator_hoac_2fa",
                    "backup_codes" => "12345678,87654321",
                    "custom_note" => "ghi_chu_them",
                    _ => "thong_tin",
                })
                .collect::<Vec<_>>()
                .join(" | ")
        };

        if kind == "s1" {
            let Ok(Some(order)) = activation_repo::find_by_id(&state.pool, order_id).await else {
                bot.send_message(chat_id, "⚠️ Không tìm thấy đơn hàng này.").await?;
                return Ok(());
            };
            if order.user_id != user.id || order.status == "REFUNDED" || !order.awaiting_customer_input {
                bot.send_message(chat_id, "ℹ️ Đơn hàng này đã hoàn tất bổ sung thông tin hoặc không còn chờ nhập.")
                    .await?;
                return Ok(());
            }
            state
                .awaiting_activation_order_input
                .write()
                .await
                .insert(telegram_id, (order.id, order.plan_id));
            let mut fields = parse_input_request_fields(&order.input_request_fields);
            if fields.is_empty() {
                fields = vec!["email".into(), "password".into(), "authenticator".into()];
            }
            let fields_vi = describe_requested_fields_vi(&fields);
            let sample = sample_for_fields(&fields);
            let note_line = if order.input_request_note.trim().is_empty() {
                String::new()
            } else {
                format!("\n📝 <b>Ghi chú từ Admin:</b> <i>{}</i>", messages::escape_html(&order.input_request_note))
            };
            bot.send_message(
                chat_id,
                format!(
                    "📝 <b>NHẬP THÔNG TIN ĐƠN #<code>{}</code></b>\n\n\
                     • Trường cần gửi: <b>{}</b>{}\n\n\
                     👉 Hãy nhắn trả lời ngay tại đây theo đúng mẫu:\n<code>{}</code>",
                    messages::escape_html(&order.order_code),
                    messages::escape_html(&fields_vi),
                    note_line,
                    messages::escape_html(&sample),
                ),
            )
            .parse_mode(ParseMode::Html)
            .reply_markup(keyboards::back_to_home_keyboard())
            .await?;
        } else if kind == "sp" {
            let Ok(Some(order)) = partner_repo::find_order_by_id(&state.pool, order_id).await else {
                bot.send_message(chat_id, "⚠️ Không tìm thấy đơn hàng này.").await?;
                return Ok(());
            };
            if order.user_id != user.id || order.status == "REFUNDED" || !order.awaiting_customer_input {
                bot.send_message(chat_id, "ℹ️ Đơn hàng này đã hoàn tất bổ sung thông tin hoặc không còn chờ nhập.")
                    .await?;
                return Ok(());
            }
            state
                .awaiting_partner_order_input
                .write()
                .await
                .insert(telegram_id, (order.id, order.partner_product_id));
            let mut fields = parse_input_request_fields(&order.input_request_fields);
            if fields.is_empty() {
                fields = vec!["email".into(), "password".into(), "authenticator".into()];
            }
            let fields_vi = describe_requested_fields_vi(&fields);
            let sample = sample_for_fields(&fields);
            let note_line = if order.input_request_note.trim().is_empty() {
                String::new()
            } else {
                format!("\n📝 <b>Ghi chú từ Admin:</b> <i>{}</i>", messages::escape_html(&order.input_request_note))
            };
            bot.send_message(
                chat_id,
                format!(
                    "📝 <b>NHẬP THÔNG TIN ĐƠN #<code>{}</code></b>\n\n\
                     • Trường cần gửi: <b>{}</b>{}\n\n\
                     👉 Hãy nhắn trả lời ngay tại đây theo đúng mẫu:\n<code>{}</code>",
                    messages::escape_html(&order.order_code),
                    messages::escape_html(&fields_vi),
                    note_line,
                    messages::escape_html(&sample),
                ),
            )
            .parse_mode(ParseMode::Html)
            .reply_markup(keyboards::back_to_home_keyboard())
            .await?;
        }
        return Ok(());
    }

    Ok(())
}
