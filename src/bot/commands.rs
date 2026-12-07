use teloxide::{
    prelude::*,
    types::{InlineKeyboardButton, InlineKeyboardMarkup, InputFile, ParseMode, WebAppInfo},
    utils::command::BotCommands,
};
use url::Url;

use crate::{
    bot::{keyboards, messages},
    domain::wallet::format_vnd,
    repo::{activation_repo, partner_repo, plan_repo, settings_repo, user_repo, wallet_repo},
    services::{partner_shop_service, referral_service},
    state::SharedState,
};

#[derive(BotCommands, Clone, Debug)]
#[command(rename_rule = "lowercase", description = "Danh sách lệnh hỗ trợ:")]
pub enum Command {
    #[command(description = "▶️ Xem menu chính")]
    Start(String),
    #[command(description = "🛍️ Xem danh sách sản phẩm")]
    Shop,
    #[command(description = "🛍️ Danh sách sản phẩm")]
    Pixel,
    #[command(description = "💳 Nạp tiền tự động qua ngân hàng (VietQR)")]
    Payadd,
    #[command(description = "🎁 Mời bạn bè & xem thống kê tiền thưởng")]
    Ref,
    #[command(description = "📘 Hướng dẫn đóng HSTT & lấy mã 2FA")]
    Guide,
}

pub async fn handle_message(bot: Bot, msg: Message, state: SharedState) -> ResponseResult<()> {
    let Some(from) = msg.from.as_ref() else {
        return Ok(());
    };
    let telegram_id = from.id.0 as i64;
    let text = msg.text().unwrap_or("").trim();

    if let Ok(cmd) = Command::parse(text, "") {
        state.awaiting_deposit_amount.write().await.remove(&telegram_id);
        state.awaiting_partner_email.write().await.remove(&telegram_id);
        match cmd {
            Command::Start(start_arg) => {
                handle_start(&bot, &msg, from, start_arg.trim(), &state).await?;
            }
            Command::Pixel | Command::Shop => {
                handle_show_plans(&bot, msg.chat.id, &state).await?;
            }
            Command::Payadd => {
                handle_payadd(&bot, msg.chat.id, telegram_id, &state).await?;
            }
            Command::Ref => {
                handle_referral_menu(&bot, msg.chat.id, telegram_id, &state).await?;
            }
            Command::Guide => {
                handle_guide(&bot, msg.chat.id, &state).await?;
            }
        }
        return Ok(());
    }

    // Handle Reply Keyboard button taps
    match text {
        keyboards::BTN_PRODUCTS | keyboards::BTN_GEMINI_PRO | keyboards::BTN_PARTNER_SHOP => {
            state.awaiting_deposit_amount.write().await.remove(&telegram_id);
            state.awaiting_partner_email.write().await.remove(&telegram_id);
            state.awaiting_partner_order_input.write().await.remove(&telegram_id);
            state.awaiting_activation_order_input.write().await.remove(&telegram_id);
            handle_show_plans(&bot, msg.chat.id, &state).await?;
            return Ok(());
        }
        keyboards::BTN_WALLET => {
            state.awaiting_deposit_amount.write().await.remove(&telegram_id);
            state.awaiting_partner_email.write().await.remove(&telegram_id);
            state.awaiting_partner_order_input.write().await.remove(&telegram_id);
            state.awaiting_activation_order_input.write().await.remove(&telegram_id);
            handle_payadd(&bot, msg.chat.id, telegram_id, &state).await?;
            return Ok(());
        }
        keyboards::BTN_ORDERS => {
            state.awaiting_deposit_amount.write().await.remove(&telegram_id);
            state.awaiting_partner_email.write().await.remove(&telegram_id);
            state.awaiting_partner_order_input.write().await.remove(&telegram_id);
            state.awaiting_activation_order_input.write().await.remove(&telegram_id);
            handle_my_orders(&bot, msg.chat.id, telegram_id, &state).await?;
            return Ok(());
        }
        keyboards::BTN_GUIDE => {
            state.awaiting_deposit_amount.write().await.remove(&telegram_id);
            state.awaiting_partner_email.write().await.remove(&telegram_id);
            state.awaiting_partner_order_input.write().await.remove(&telegram_id);
            state.awaiting_activation_order_input.write().await.remove(&telegram_id);
            handle_guide(&bot, msg.chat.id, &state).await?;
            return Ok(());
        }
        keyboards::BTN_REFERRAL => {
            state.awaiting_deposit_amount.write().await.remove(&telegram_id);
            state.awaiting_partner_email.write().await.remove(&telegram_id);
            state.awaiting_partner_order_input.write().await.remove(&telegram_id);
            state.awaiting_activation_order_input.write().await.remove(&telegram_id);
            handle_referral_menu(&bot, msg.chat.id, telegram_id, &state).await?;
            return Ok(());
        }
        _ => {}
    }

    // 1. Check deferred AFTER_BUY form input for Server 2 / Server 3 orders
    let awaiting_partner_after = state
        .awaiting_partner_order_input
        .read()
        .await
        .get(&telegram_id)
        .copied();

    if let Some((order_id, product_id)) = awaiting_partner_after {
        let Ok(Some(user)) = user_repo::find_by_telegram_id(&state.pool, telegram_id).await else {
            state.awaiting_partner_order_input.write().await.remove(&telegram_id);
            bot.send_message(msg.chat.id, "⚠️ Vui lòng bấm /start trước để khởi tạo ví.")
                .await?;
            return Ok(());
        };
        let form_mode = partner_repo::find_product_by_id(&state.pool, product_id)
            .await
            .ok()
            .flatten()
            .map(|p| p.form_mode)
            .unwrap_or_else(|| "email_only".to_string());
        let (cust_email, cust_input) = if form_mode == "email_only" {
            (Some(text), None)
        } else {
            (None, Some(text))
        };
        match partner_shop_service::submit_after_buy_partner_input(
            &state,
            &user,
            order_id,
            cust_email,
            cust_input,
        )
        .await
        {
            Ok((updated, _prod, _disp)) => {
                state.awaiting_partner_order_input.write().await.remove(&telegram_id);
                let reply = format!(
                    "📩 <b>ĐÃ GHI NHẬN THÔNG TIN CHO ĐƠN #<code>{}</code>!</b>\n\n\
                     • Sản phẩm: <b>{}</b> x{}\n\
                     • Trạng thái: ⏳ <b>Đã chuyển quản trị viên xử lý</b>\n\n\
                     ✅ Hệ thống sẽ gửi kết quả ngay tại đây khi đơn hoàn tất!",
                    updated.order_code,
                    messages::escape_html(&updated.product_name),
                    updated.quantity,
                );
                bot.send_message(msg.chat.id, reply)
                    .parse_mode(ParseMode::Html)
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;
            }
            Err(crate::error::AppError::Validation(vmsg)) => {
                bot.send_message(msg.chat.id, format!("⚠️ {vmsg}\n\nVui lòng gửi lại đúng thông tin:"))
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;
            }
            Err(err) => {
                state.awaiting_partner_order_input.write().await.remove(&telegram_id);
                bot.send_message(msg.chat.id, format!("❌ {err}"))
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;
            }
        }
        return Ok(());
    }

    // 2. Check deferred AFTER_BUY form input for Server 1 orders
    let awaiting_act_after = state
        .awaiting_activation_order_input
        .read()
        .await
        .get(&telegram_id)
        .copied();

    if let Some((order_id, plan_id)) = awaiting_act_after {
        let Ok(Some(user)) = user_repo::find_by_telegram_id(&state.pool, telegram_id).await else {
            state.awaiting_activation_order_input.write().await.remove(&telegram_id);
            bot.send_message(msg.chat.id, "⚠️ Vui lòng bấm /start trước để khởi tạo ví.")
                .await?;
            return Ok(());
        };
        let req_fields = activation_repo::find_by_id(&state.pool, order_id)
            .await
            .ok()
            .flatten()
            .map(|o| crate::domain::activation_order::parse_input_request_fields(&o.input_request_fields))
            .unwrap_or_default();

        let plan_mode = plan_repo::find_by_id(&state.pool, plan_id)
            .await
            .ok()
            .flatten()
            .map(|p| p.form_mode)
            .unwrap_or_else(|| "mail_pass_2fa".to_string());

        let parts: Vec<&str> = text.split('|').map(str::trim).collect();
        let (email, pass, two_fa, backups, custom_note) = if !req_fields.is_empty() {
            let pick = |field_name: &str| -> &str {
                req_fields
                    .iter()
                    .position(|f| f == field_name)
                    .and_then(|idx| parts.get(idx).copied())
                    .unwrap_or("")
            };
            let b: Option<Vec<String>> = {
                let raw = pick("backup_codes");
                (!raw.is_empty()).then(|| vec![raw.to_string()])
            };
            let cn = if req_fields.len() == 1 && req_fields[0] == "custom_note" {
                Some(text)
            } else {
                let raw = pick("custom_note");
                (!raw.is_empty()).then_some(raw)
            };
            (pick("email"), pick("password"), pick("authenticator"), b, cn)
        } else {
            match plan_mode.as_str() {
                "email_only" => (text, "", "", None, None),
                "custom_note" => ("", "", "", None, Some(text)),
                _ => {
                    let e = parts.first().copied().unwrap_or("");
                    let p = parts.get(1).copied().unwrap_or("");
                    let t = parts.get(2).copied().unwrap_or("");
                    let b: Option<Vec<String>> = parts
                        .get(3)
                        .copied()
                        .filter(|s| !s.is_empty())
                        .map(|s| vec![s.to_string()]);
                    (e, p, t, b, None)
                }
            }
        };

        match state
            .activation_service
            .submit_after_buy_input_for_user(
                &user,
                order_id,
                email,
                pass,
                two_fa,
                backups.as_deref(),
                custom_note,
            )
            .await
        {
            Ok((updated, plan, normalized)) => {
                state.awaiting_activation_order_input.write().await.remove(&telegram_id);
                let reply = format!(
                    "📩 <b>ĐÃ GHI NHẬN THÔNG TIN ĐƠN #<code>{}</code>!</b>\n\n\
                     • Sản phẩm: <b>{}</b>\n\
                     • Trạng thái: ⏳ <b>Đã chuyển xử lý ngay</b>\n\n\
                     ✅ Bot sẽ tự động báo kết quả ngay khi kích hoạt xong!",
                    updated.order_code,
                    messages::escape_html(&plan.name),
                );
                bot.send_message(msg.chat.id, reply)
                    .parse_mode(ParseMode::Html)
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;

                if let Some(admin_id) = state.config.admin_telegram_id {
                    let admin_msg = format!(
                        "📩 <b>[Server 1] KHÁCH ĐÃ GỬI THÔNG TIN SAU KHI MUA!</b>\n\n\
                         • Mã đơn: <code>{}</code>\n\
                         • Gói: <b>{}</b>\n\
                         • Khách: <b>{}</b> (TG ID: <code>{}</code>)\n\
                         📋 <b>Thông tin chuẩn:</b>\n<code>{}</code>",
                        updated.order_code,
                        messages::escape_html(&plan.name),
                        messages::escape_html(&user.full_name),
                        user.telegram_id,
                        messages::escape_html(&normalized.formatted_line),
                    );
                    let _ = state
                        .bot
                        .send_message(ChatId(admin_id), admin_msg)
                        .parse_mode(ParseMode::Html)
                        .await;
                }
            }
            Err(crate::error::AppError::Validation(vmsg)) => {
                bot.send_message(msg.chat.id, format!("⚠️ {vmsg}\n\nVui lòng gửi lại đúng thông tin:"))
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;
            }
            Err(err) => {
                state.awaiting_activation_order_input.write().await.remove(&telegram_id);
                bot.send_message(msg.chat.id, format!("❌ {err}"))
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;
            }
        }
        return Ok(());
    }

    // Check if user is entering an Email for an upgrade/add_mail product
    let awaiting_email = state
        .awaiting_partner_email
        .read()
        .await
        .get(&telegram_id)
        .copied();

    if let Some((product_id, qty)) = awaiting_email {
        let Ok(Some(user)) = user_repo::find_by_telegram_id(&state.pool, telegram_id).await else {
            state.awaiting_partner_email.write().await.remove(&telegram_id);
            bot.send_message(msg.chat.id, "⚠️ Vui lòng bấm /start trước để khởi tạo ví.")
                .await?;
            return Ok(());
        };

        let form_mode = partner_repo::find_product_by_id(&state.pool, product_id)
            .await
            .ok()
            .flatten()
            .map(|p| p.form_mode)
            .unwrap_or_else(|| "email_only".to_string());

        let (cust_email, cust_input) = if form_mode == "email_only" {
            (Some(text.to_string()), None)
        } else {
            (None, Some(text.to_string()))
        };

        let _ = bot
            .send_message(msg.chat.id, "⏳ Đang kiểm tra & xử lý đơn hàng, vui lòng đợi giây lát...")
            .await;

        match partner_shop_service::purchase_partner_product(
            &state,
            user,
            product_id,
            qty,
            cust_email,
            cust_input,
        )
        .await
        {
            Ok(outcome) => {
                state.awaiting_partner_email.write().await.remove(&telegram_id);
                let support_handle = settings_repo::get_settings(&state.pool)
                    .await
                    .map(|s| s.support_handle)
                    .unwrap_or_else(|_| state.config.support_handle.clone());
                let support_link = messages::render_support_link_html(&support_handle);

                if outcome.is_pending_manual {
                    let info_line = match form_mode.as_str() {
                        "mail_pass_2fa" => "• Thông tin tài khoản: <i>Đã mã hóa bảo mật &amp; chuyển Admin xử lý</i>\n".to_string(),
                        "custom_note" => "• Thông tin yêu cầu: <i>Đã ghi nhận &amp; chuyển Admin xử lý</i>\n".to_string(),
                        _ => outcome
                            .order
                            .customer_email
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .map(|e| format!("• Email nhận: <code>{}</code>\n", messages::escape_html(e)))
                            .unwrap_or_default(),
                    };
                    let reply = format!(
                        "⏳ <b>ĐẶT ĐƠN HÀNG THÀNH CÔNG!</b>\n\n\
                         • Mã đơn: <code>{}</code>\n\
                         • Sản phẩm: <b>{}</b> x{}\n\
                         {}\
                         • Đã thanh toán: <b>{} đ</b>\n\
                         • Số dư còn lại: <b>{} đ</b>\n\n\
                         📌 Đơn hàng đã được chuyển cho quản trị viên xử lý. Bạn sẽ nhận được thông báo ngay khi hoàn tất!\n\
                         🛟 Hỗ trợ: {}",
                        outcome.order.order_code,
                        messages::escape_html(&outcome.order.product_name),
                        outcome.order.quantity,
                        info_line,
                        format_vnd(outcome.order.total_sell_price_vnd),
                        format_vnd(outcome.remaining_balance_vnd),
                        support_link,
                    );
                    bot.send_message(msg.chat.id, reply)
                        .parse_mode(ParseMode::Html)
                        .reply_markup(keyboards::back_to_home_keyboard())
                        .await?;
                } else {
                    let items_block = outcome
                        .items
                        .iter()
                        .enumerate()
                        .map(|(i, item)| {
                            format!("{}. <code>{}</code>", i + 1, messages::escape_html(item))
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    let reply = format!(
                        "🎉 <b>MUA HÀNG THÀNH CÔNG!</b>\n\n\
                         • Mã đơn: <code>{}</code>\n\
                         • Sản phẩm: <b>{}</b> x{}\n\
                         • Đã thanh toán: <b>{} đ</b>\n\
                         • Số dư còn lại: <b>{} đ</b>\n\n\
                         🔑 <b>Thông tin xử lý / bàn giao (chạm để copy):</b>\n\
                         {}\n\n\
                         🛟 Hỗ trợ: {}",
                        outcome.order.order_code,
                        messages::escape_html(&outcome.order.product_name),
                        outcome.order.quantity,
                        format_vnd(outcome.order.total_sell_price_vnd),
                        format_vnd(outcome.remaining_balance_vnd),
                        items_block,
                        support_link,
                    );
                    bot.send_message(msg.chat.id, reply)
                        .parse_mode(ParseMode::Html)
                        .reply_markup(keyboards::back_to_home_keyboard())
                        .await?;
                }
            }
            Err(crate::error::AppError::Validation(vmsg)) => {
                // Keep awaiting state so user can re-type valid input immediately
                bot.send_message(msg.chat.id, format!("⚠️ {vmsg}\n\nVui lòng gửi lại đúng thông tin:"))
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;
            }
            Err(err) => {
                state.awaiting_partner_email.write().await.remove(&telegram_id);
                bot.send_message(msg.chat.id, format!("❌ {err}"))
                    .reply_markup(keyboards::back_to_home_keyboard())
                    .await?;
            }
        }
        return Ok(());
    }

    // Check if user is entering a custom deposit amount
    let is_awaiting = state
        .awaiting_deposit_amount
        .read()
        .await
        .contains(&telegram_id);

    if is_awaiting {
        let digits_only: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
        let Ok(amount_vnd) = digits_only.parse::<i64>() else {
            bot.send_message(
                msg.chat.id,
                "⚠️ Số tiền không hợp lệ. Vui lòng chỉ nhập số (ví dụ: <code>50000</code> hoặc <code>100000</code>):",
            )
            .parse_mode(ParseMode::Html)
            .reply_markup(keyboards::back_to_home_keyboard())
            .await?;
            return Ok(());
        };

        let min_deposit = settings_repo::get_settings(&state.pool)
            .await
            .map(|s| s.min_deposit_vnd)
            .unwrap_or(10_000);

        if amount_vnd < min_deposit {
            bot.send_message(
                msg.chat.id,
                format!(
                    "⚠️ Số tiền nạp tối thiểu mỗi lần là <b>{} đ</b>. Vui lòng nhập số tiền lớn hơn hoặc bằng {} đ:",
                    format_vnd(min_deposit),
                    format_vnd(min_deposit)
                ),
            )
            .parse_mode(ParseMode::Html)
            .reply_markup(keyboards::back_to_home_keyboard())
            .await?;
            return Ok(());
        }

        state.awaiting_deposit_amount.write().await.remove(&telegram_id);
        send_vietqr_deposit_photo(&bot, msg.chat.id, telegram_id, amount_vnd, &state).await?;
    }

    Ok(())
}

/// Helper: Create VietQR payment and send the QR image directly inside Telegram chat.
pub async fn send_vietqr_deposit_photo(
    bot: &Bot,
    chat_id: ChatId,
    telegram_id: i64,
    amount_vnd: i64,
    state: &SharedState,
) -> ResponseResult<()> {
    let Ok(Some(user)) = user_repo::find_by_telegram_id(&state.pool, telegram_id).await else {
        bot.send_message(chat_id, "⚠️ Vui lòng bấm /start trước để khởi tạo ví.")
            .await?;
        return Ok(());
    };

    match state.payos_service.create_topup_link(user.id, amount_vnd).await {
        Ok(created) => {
            let caption = messages::vietqr_photo_caption(
                created.deposit.order_code,
                created.deposit.amount_vnd,
                &created.deposit.description,
                created.account_number.as_deref(),
                created.account_name.as_deref(),
            );
            let encoded_qr: String =
                url::form_urlencoded::byte_serialize(created.qr_code.as_bytes()).collect();
            let qr_image_url = format!(
                "https://api.qrserver.com/v1/create-qr-code/?size=420x420&margin=16&data={encoded_qr}"
            );

            let kb = keyboards::vietqr_payment_actions_keyboard(created.deposit.order_code);
            if let Ok(parsed_url) = Url::parse(&qr_image_url) {
                let photo_res = bot
                    .send_photo(chat_id, InputFile::url(parsed_url))
                    .caption(caption.clone())
                    .parse_mode(ParseMode::Html)
                    .reply_markup(kb.clone())
                    .await;

                if photo_res.is_ok() {
                    return Ok(());
                }
            }

            // Fallback to text if photo send fails
            bot.send_message(chat_id, caption)
                .parse_mode(ParseMode::Html)
                .reply_markup(kb)
                .await?;
        }
        Err(err) => {
            tracing::error!(error = ?err, "Failed to create VietQR topup link");
            bot.send_message(chat_id, format!("⚠️ Không thể tạo mã nạp tiền lúc này: {err}"))
                .reply_markup(keyboards::back_to_home_keyboard())
                .await?;
        }
    }

    Ok(())
}

/// Reusable home menu screen (used by `/start` and `back:home`).
pub async fn send_home_menu(
    bot: &Bot,
    chat_id: ChatId,
    telegram_id: i64,
    fallback_name: &str,
    state: &SharedState,
) -> ResponseResult<()> {
    let settings = settings_repo::get_settings(&state.pool).await.ok();
    let reward_vnd = settings
        .as_ref()
        .map(|s| s.referral_reward_vnd)
        .unwrap_or(state.config.referral_reward_vnd);
    let referred_bonus_vnd = settings
        .as_ref()
        .map(|s| s.referred_bonus_vnd)
        .unwrap_or(2_000);
    let min_first_deposit = settings
        .as_ref()
        .map(|s| s.referral_min_first_deposit_vnd)
        .unwrap_or(10_000);
    let support_handle = settings
        .as_ref()
        .map(|s| s.support_handle.as_str())
        .unwrap_or(state.config.support_handle.as_str());

    let (full_name, ref_code, balance) =
        match user_repo::find_by_telegram_id(&state.pool, telegram_id).await {
            Ok(Some(user)) => {
                let bal = wallet_repo::get_by_user_id(&state.pool, user.id)
                    .await
                    .map(|w| w.balance_vnd)
                    .unwrap_or(0);
                (user.full_name, user.ref_code, bal)
            }
            _ => (fallback_name.to_string(), "START".to_string(), 0),
        };

    let bot_username = bot
        .get_me()
        .await
        .ok()
        .and_then(|me| me.username.clone())
        .unwrap_or_else(|| "your_bot".to_string());
    let ref_link = format!("https://t.me/{}?start=ref_{}", bot_username, ref_code);

    let text = messages::welcome_message(
        &full_name,
        balance,
        &ref_link,
        reward_vnd,
        referred_bonus_vnd,
        min_first_deposit,
        support_handle,
    );

    bot.send_message(chat_id, text)
        .parse_mode(ParseMode::Html)
        .reply_markup(keyboards::main_reply_keyboard())
        .await?;

    Ok(())
}

async fn handle_start(
    bot: &Bot,
    msg: &Message,
    from: &teloxide::types::User,
    start_arg: &str,
    state: &SharedState,
) -> ResponseResult<()> {
    let telegram_id = from.id.0 as i64;
    let full_name = match &from.last_name {
        Some(last) if !last.is_empty() => format!("{} {}", from.first_name, last),
        _ => from.first_name.clone(),
    };

    let ref_code_opt = start_arg
        .strip_prefix("ref_")
        .or(if !start_arg.is_empty() {
            Some(start_arg)
        } else {
            None
        });

    let mut referrer = None;
    if let Some(code) = ref_code_opt {
        if let Ok(Some(found)) = user_repo::find_by_ref_code(&state.pool, code).await {
            if found.telegram_id != telegram_id {
                referrer = Some(found);
            }
        }
    }

    let Ok(mut tx) = state.pool.begin().await else {
        bot.send_message(msg.chat.id, "⚠️ Hệ thống đang bận, vui lòng thử lại sau.")
            .await?;
        return Ok(());
    };

    let settings = settings_repo::get_settings(&state.pool).await.ok();
    let reward_vnd = settings
        .as_ref()
        .map(|s| s.referral_reward_vnd)
        .unwrap_or(state.config.referral_reward_vnd);
    let referred_bonus_vnd = settings
        .as_ref()
        .map(|s| s.referred_bonus_vnd)
        .unwrap_or(2_000);
    let min_first_deposit = settings
        .as_ref()
        .map(|s| s.referral_min_first_deposit_vnd)
        .unwrap_or(10_000);

    let ensured = user_repo::ensure_user_with_wallet(
        &mut tx,
        telegram_id,
        from.username.as_deref(),
        &full_name,
        referrer.as_ref().map(|r| r.id),
        reward_vnd,
        referred_bonus_vnd,
    )
    .await;

    let (user, is_new) = match ensured {
        Ok(pair) => {
            if tx.commit().await.is_err() {
                bot.send_message(msg.chat.id, "⚠️ Lỗi lưu dữ liệu, vui lòng thử lại.")
                    .await?;
                return Ok(());
            }
            pair
        }
        Err(err) => {
            tracing::error!(error = ?err, "Failed to ensure user on /start");
            bot.send_message(msg.chat.id, "⚠️ Không thể khởi tạo tài khoản, vui lòng thử lại.")
                .await?;
            return Ok(());
        }
    };

    if is_new {
        if let Some(ref_user) = referrer {
            let notice = messages::referral_joined_notification(
                &user.full_name,
                reward_vnd,
                min_first_deposit,
            );
            let _ = bot
                .send_message(ChatId(ref_user.telegram_id), notice)
                .parse_mode(ParseMode::Html)
                .await;
        }
    }

    send_home_menu(bot, msg.chat.id, telegram_id, &full_name, state).await
}

pub async fn handle_show_plans(
    bot: &Bot,
    chat_id: ChatId,
    state: &SharedState,
) -> ResponseResult<()> {
    let settings = match settings_repo::get_settings(&state.pool).await {
        Ok(s) => s,
        Err(err) => {
            tracing::error!(error = ?err, "Failed to load settings in handle_show_plans");
            bot.send_message(chat_id, "⚠️ Không thể tải danh sách sản phẩm lúc này.")
                .await?;
            return Ok(());
        }
    };

    let s1_count = if settings.server1_visible {
        plan_repo::list_active_plans(&state.pool)
            .await
            .map(|v| v.len())
            .unwrap_or(0)
    } else {
        0
    };
    let s2_count = if settings.server2_visible {
        partner_repo::list_active_products_by_provider(&state.pool, "altivox")
            .await
            .map(|v| v.len())
            .unwrap_or(0)
    } else {
        0
    };
    let s3_count = if settings.server3_visible {
        partner_repo::list_active_products_by_provider(&state.pool, "partner_v1")
            .await
            .map(|v| v.len())
            .unwrap_or(0)
    } else {
        0
    };

    if s1_count == 0 && s2_count == 0 && s3_count == 0 {
        bot.send_message(
            chat_id,
            "🔧 Các Server sản phẩm hiện đang tạm đóng hoặc bảo trì. Vui lòng quay lại sau!",
        )
        .reply_markup(keyboards::back_to_home_keyboard())
        .await?;
        return Ok(());
    }

    let text = "🛍️ <b>CHỌN SERVER SẢN PHẨM</b>\n\n\
        👇 Vui lòng chọn <b>Server</b> bạn muốn xem danh mục &amp; bảng giá bên dưới:";

    bot.send_message(chat_id, text)
        .parse_mode(ParseMode::Html)
        .reply_markup(keyboards::server_selection_keyboard(
            &settings, s1_count, s2_count, s3_count,
        ))
        .await?;

    Ok(())
}

pub async fn handle_show_partner_shop(
    bot: &Bot,
    chat_id: ChatId,
    state: &SharedState,
) -> ResponseResult<()> {
    handle_show_plans(bot, chat_id, state).await
}

pub async fn handle_payadd(
    bot: &Bot,
    chat_id: ChatId,
    telegram_id: i64,
    state: &SharedState,
) -> ResponseResult<()> {
    let balance = match user_repo::find_by_telegram_id(&state.pool, telegram_id).await {
        Ok(Some(user)) => wallet_repo::get_by_user_id(&state.pool, user.id)
            .await
            .map(|w| w.balance_vnd)
            .unwrap_or(0),
        _ => 0,
    };

    let settings = settings_repo::get_settings(&state.pool).await.ok();
    let min_deposit = settings.as_ref().map(|s| s.min_deposit_vnd).unwrap_or(10_000);
    let quick_amounts = settings
        .as_ref()
        .map(|s| s.parsed_quick_amounts())
        .unwrap_or_else(|| vec![40_000, 80_000, 150_000, 300_000]);

    let msg = format!(
        "💰 <b>Ví của bạn</b>\n\
         • Số dư khả dụng: <b>{} đ</b>\n\
         • Nạp tối thiểu mỗi lần: <b>{} đ</b>\n\n\
         💳 <b>Nạp tiền tự động qua chuyển khoản ngân hàng (VietQR 24/7)</b>\n\
         Chọn mệnh giá nạp nhanh hoặc bấm <b>✏️ Nhập số tiền khác</b> bên dưới:",
        format_vnd(balance),
        format_vnd(min_deposit),
    );

    bot.send_message(chat_id, msg)
        .parse_mode(ParseMode::Html)
        .reply_markup(keyboards::payos_amount_keyboard(None, min_deposit, &quick_amounts))
        .await?;

    Ok(())
}

async fn handle_my_orders(
    bot: &Bot,
    chat_id: ChatId,
    telegram_id: i64,
    state: &SharedState,
) -> ResponseResult<()> {
    let Ok(Some(user)) = user_repo::find_by_telegram_id(&state.pool, telegram_id).await else {
        bot.send_message(chat_id, "Vui lòng gõ /start trước để khởi tạo tài khoản.")
            .await?;
        return Ok(());
    };

    let orders = activation_repo::list_by_user(&state.pool, user.id, 10)
        .await
        .unwrap_or_default();
    let partner_orders = partner_repo::list_orders_by_user(&state.pool, user.id, 5)
        .await
        .unwrap_or_default();

    if orders.is_empty() && partner_orders.is_empty() {
        bot.send_message(
            chat_id,
            "📦 Bạn chưa có đơn hàng nào. Gõ /pixel hoặc /shop để mua hàng ngay!",
        )
        .reply_markup(keyboards::back_to_home_keyboard())
        .await?;
        return Ok(());
    }

    let mut lines = Vec::new();
    if !orders.is_empty() {
        lines.push("📦 <b>Đơn hàng dịch vụ gần nhất:</b>".to_string());
        for o in orders {
            let icon = match o.status.as_str() {
                "COMPLETED" => "✅",
                "REFUNDED" => "↩️",
                "PROCESSING" => "⚙️",
                _ => "⏳",
            };
            let mut line = format!(
                "{} <code>{}</code> | {} | <b>{} đ</b> | <i>{}</i>",
                icon,
                o.order_code,
                messages::escape_html(&o.gmail_masked),
                format_vnd(o.price_paid_vnd),
                o.status
            );
            if let Some(ref res) = o.external_result {
                if res.starts_with("http://") || res.starts_with("https://") {
                    line.push_str(&format!("\n   🔗 Link ưu đãi: <code>{}</code>", messages::escape_html(res)));
                }
            }
            lines.push(line);
        }
    }

    if !partner_orders.is_empty() {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push("🛍️ <b>Đơn tài khoản &amp; Key gần nhất:</b>".to_string());
        for po in partner_orders {
            let icon = match po.status.as_str() {
                "COMPLETED" => "✅",
                "REFUNDED" => "↩️",
                "PENDING" => "⏳",
                _ => "⚙️",
            };
            let mut line = format!(
                "{} <code>{}</code> | {} x{} | <b>{} đ</b> | <i>{}</i>",
                icon,
                po.order_code,
                messages::escape_html(&po.product_name),
                po.quantity,
                format_vnd(po.total_sell_price_vnd),
                po.status
            );
            if po.status == "COMPLETED" {
                let items = partner_shop_service::decrypt_order_items(state, &po);
                let support_handle = settings_repo::get_settings(&state.pool)
                    .await
                    .map(|s| s.support_handle)
                    .unwrap_or_else(|_| state.config.support_handle.clone());
                for item in items.iter().take(3) {
                    let safe_item = messages::sanitize_telegram_handles(item, &support_handle);
                    line.push_str(&format!("\n   🔑 <code>{}</code>", messages::escape_html(&safe_item)));
                }
            }
            lines.push(line);
        }
    }

    bot.send_message(chat_id, lines.join("\n"))
        .parse_mode(ParseMode::Html)
        .reply_markup(keyboards::back_to_home_keyboard())
        .await?;

    Ok(())
}

async fn handle_guide(bot: &Bot, chat_id: ChatId, state: &SharedState) -> ResponseResult<()> {
    let guide_url = state.config.guide_url(None);
    let mut rows = Vec::new();
    if let Ok(url) = Url::parse(&guide_url) {
        if url.scheme() == "https" {
            rows.push(vec![InlineKeyboardButton::web_app(
                "📘 Mở trang hướng dẫn 6 bước (đóng HSTT & 2FA)",
                WebAppInfo { url },
            )]);
        } else {
            rows.push(vec![InlineKeyboardButton::url(
                "📘 Mở trang hướng dẫn 6 bước (đóng HSTT & 2FA)",
                url,
            )]);
        }
    }
    rows.push(vec![InlineKeyboardButton::callback(
        "⬅️ Quay lại menu chính",
        "back:home",
    )]);

    let text = "📘 <b>Hướng dẫn 6 bước chuẩn bị Gmail trước khi kích hoạt Gemini Pro</b>\n\n\
        <b>Phần 1 — Dọn sạch hồ sơ thanh toán Google (HSTT):</b>\n\
        1️⃣ Mở cài đặt Google Payments &amp; chọn đóng hồ sơ cũ\n\
        2️⃣ Chọn lý do &amp; xác nhận đóng hồ sơ\n\
        3️⃣ Tải lại trang kiểm tra dọn sạch toàn bộ hồ sơ\n\n\
        <b>Phần 2 — Bật bảo mật 2 lớp (2FA Authenticator):</b>\n\
        4️⃣ Mở cài đặt Authenticator Google\n\
        5️⃣ Bấm \"Không thể quét được mã?\" lấy chuỗi khóa 2FA 32 ký tự\n\
        6️⃣ Lấy mã OTP 6 số (có sẵn công cụ ngay trên trang) &amp; hoàn tất bật 2FA\n\n\
        👇 Bấm nút bên dưới để mở trang hướng dẫn chi tiết:";

    bot.send_message(chat_id, text)
        .parse_mode(ParseMode::Html)
        .reply_markup(InlineKeyboardMarkup::new(rows))
        .await?;

    Ok(())
}

async fn handle_referral_menu(
    bot: &Bot,
    chat_id: ChatId,
    telegram_id: i64,
    state: &SharedState,
) -> ResponseResult<()> {
    let Ok(Some(user)) = user_repo::find_by_telegram_id(&state.pool, telegram_id).await else {
        bot.send_message(chat_id, "Vui lòng gõ /start trước để khởi tạo tài khoản.")
            .await?;
        return Ok(());
    };

    let settings = settings_repo::get_settings(&state.pool).await.ok();
    let reward_vnd = settings
        .as_ref()
        .map(|s| s.referral_reward_vnd)
        .unwrap_or(state.config.referral_reward_vnd);
    let referred_bonus_vnd = settings
        .as_ref()
        .map(|s| s.referred_bonus_vnd)
        .unwrap_or(2_000);
    let min_first_deposit = settings
        .as_ref()
        .map(|s| s.referral_min_first_deposit_vnd)
        .unwrap_or(10_000);

    let summary = match referral_service::get_referral_summary(&state.pool, user.id).await {
        Ok(s) => s,
        Err(err) => {
            tracing::error!(error = ?err, "Failed to load referral summary");
            bot.send_message(chat_id, "⚠️ Không thể tải thống kê mời bạn bè lúc này.")
                .await?;
            return Ok(());
        }
    };

    let bot_username = bot
        .get_me()
        .await
        .ok()
        .and_then(|me| me.username.clone())
        .unwrap_or_else(|| "your_bot".to_string());
    let ref_link = format!("https://t.me/{}?start=ref_{}", bot_username, user.ref_code);

    let text = messages::referral_dashboard_message(
        &ref_link,
        reward_vnd,
        referred_bonus_vnd,
        min_first_deposit,
        &summary,
    );

    bot.send_message(chat_id, text)
        .parse_mode(ParseMode::Html)
        .reply_markup(keyboards::back_to_home_keyboard())
        .await?;

    Ok(())
}
