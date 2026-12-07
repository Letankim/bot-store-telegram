use crate::domain::{
    gemini_plan::GeminiPlan, partner_shop::PartnerProduct, wallet::format_vnd,
};

/// Escape HTML special characters for Telegram `ParseMode::Html`.
pub fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Extract clean Telegram username without leading `@` or URL prefix (default: `kim12ad`).
pub fn normalize_support_username(support_handle: &str) -> String {
    let trimmed = support_handle.trim();
    let without_url = trimmed
        .strip_prefix("https://t.me/")
        .or_else(|| trimmed.strip_prefix("http://t.me/"))
        .or_else(|| trimmed.strip_prefix("t.me/"))
        .unwrap_or(trimmed);
    let clean: String = without_url
        .trim_start_matches('@')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if clean.is_empty() {
        "kim12ad".to_string()
    } else {
        clean
    }
}

/// Render clickable HTML Telegram support link: `<a href="https://t.me/kim12ad">@kim12ad</a>`.
pub fn render_support_link_html(support_handle: &str) -> String {
    let uname = normalize_support_username(support_handle);
    format!("<a href=\"https://t.me/{uname}\">@{uname}</a>")
}

/// Replace ALL external Telegram links (`t.me/...`, `telegram.me/...`, `telegram.dog/...`)
/// and standalone Telegram `@username` mentions with the shop's own support handle
/// (default `@kim12ad` / `https://t.me/kim12ad`), while preserving real email addresses
/// (like `customer@gmail.com`) and email domains (`@gmail.com`).
pub fn sanitize_telegram_handles(input: &str, support_handle: &str) -> String {
    let target_uname = normalize_support_username(support_handle);
    let target_at = format!("@{target_uname}");
    let target_url = format!("https://t.me/{target_uname}");

    // Pass 1: Replace Telegram URLs (https://t.me/..., http://t.me/..., t.me/..., telegram.me/..., telegram.dog/...)
    let mut pass1 = String::with_capacity(input.len());
    let lower = input.to_ascii_lowercase();
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let url_prefixes = [
        "https://t.me/",
        "http://t.me/",
        "https://www.t.me/",
        "http://www.t.me/",
        "https://telegram.me/",
        "http://telegram.me/",
        "https://telegram.dog/",
        "http://telegram.dog/",
        "t.me/",
        "telegram.me/",
        "telegram.dog/",
    ];

    while i < input.len() {
        let mut matched_prefix_len: Option<usize> = None;
        let rest_lower = &lower[i..];
        for pref in url_prefixes {
            if rest_lower.starts_with(pref) {
                // For bare domain (`t.me/`, `telegram.me/`, `telegram.dog/`), ensure not part of a longer hostname
                let is_bare = !pref.starts_with("http");
                let prev_ok = if !is_bare || i == 0 {
                    true
                } else {
                    let prev = bytes[i - 1];
                    !(prev.is_ascii_alphanumeric() || prev == b'.' || prev == b'-' || prev == b'_')
                };
                if prev_ok {
                    matched_prefix_len = Some(pref.len());
                    break;
                }
            }
        }

        if let Some(plen) = matched_prefix_len {
            let mut end = i + plen;
            while end < input.len() {
                let b = bytes[end];
                if b.is_ascii_alphanumeric()
                    || matches!(b, b'_' | b'/' | b'+' | b'-' | b'.' | b'?' | b'=' | b'&' | b'%' | b'~' | b'#')
                {
                    end += 1;
                } else {
                    break;
                }
            }
            // Trim trailing sentence punctuation
            while end > i + plen
                && matches!(
                    bytes[end - 1],
                    b'.' | b',' | b')' | b']' | b'!' | b'?' | b':' | b';'
                )
            {
                end -= 1;
            }
            pass1.push_str(&target_url);
            i = end;
        } else {
            let ch = input[i..].chars().next().unwrap_or('\0');
            pass1.push(ch);
            i += ch.len_utf8();
        }
    }

    // Pass 2: Replace standalone `@username` mentions (preserving emails like `user@gmail.com` and `@gmail.com`)
    let mut out = String::with_capacity(pass1.len());
    let p_bytes = pass1.as_bytes();
    let mut j = 0usize;
    while j < pass1.len() {
        if p_bytes[j] == b'@' {
            let prev_is_email_local = j > 0 && {
                let prev = p_bytes[j - 1];
                prev.is_ascii_alphanumeric()
                    || matches!(prev, b'.' | b'_' | b'%' | b'+' | b'-')
            };

            if !prev_is_email_local && j + 1 < pass1.len() && p_bytes[j + 1].is_ascii_alphabetic() {
                let mut end = j + 1;
                while end < pass1.len()
                    && (p_bytes[end].is_ascii_alphanumeric() || p_bytes[end] == b'_')
                {
                    end += 1;
                }
                let uname_len = end - (j + 1);
                // Check if followed by `.<tld>` (e.g. `@gmail.com`, `@icloud.com`) -> email domain, keep as-is
                let followed_by_tld = end + 2 < pass1.len()
                    && p_bytes[end] == b'.'
                    && p_bytes[end + 1].is_ascii_alphabetic()
                    && p_bytes[end + 2].is_ascii_alphabetic();

                if uname_len >= 3 && !followed_by_tld {
                    out.push_str(&target_at);
                    j = end;
                    continue;
                }
            }
        }
        let ch = pass1[j..].chars().next().unwrap_or('\0');
        out.push(ch);
        j += ch.len_utf8();
    }

    out
}

/// Sanitize external Telegram handles/links to our support handle, escape HTML,
/// and turn `@kim12ad` / `https://t.me/kim12ad` into clickable HTML links `<a href="https://t.me/kim12ad">@kim12ad</a>`.
pub fn format_safe_telegram_html(input: &str, support_handle: &str) -> String {
    let sanitized = sanitize_telegram_handles(input, support_handle);
    let escaped = escape_html(&sanitized);
    let uname = normalize_support_username(support_handle);
    let target_url = format!("https://t.me/{uname}");
    let target_at = format!("@{uname}");
    let link_html = format!("<a href=\"{target_url}\">{target_at}</a>");

    // Replace URL occurrences first with a placeholder so we don't double-link `@uname` inside the HTML
    const PLACEHOLDER: &str = "\x1F__TG_SUPPORT_LINK__\x1F";
    let step1 = escaped.replace(&target_url, PLACEHOLDER);
    let step2 = step1.replace(&target_at, PLACEHOLDER);
    step2.replace(PLACEHOLDER, &link_html)
}

const WEB_TLDS: &[&str] = &[
    "com", "net", "org", "io", "vn", "online", "me", "gg", "be", "ly", "ai", "app", "site",
    "xyz", "pro", "co", "shop", "store", "top", "vip", "cc", "tv", "info", "dev", "club",
    "link", "click", "so", "xin", "now", "edu", "gov", "us", "uk", "ru", "cn", "jp", "kr",
    "in", "de", "fr", "eu", "asia", "tech", "cloud", "live", "one", "fun", "icu", "pw",
    "to", "sh", "is", "gl", "yt", "id", "page", "work", "space", "digital", "world",
    "today", "email", "services", "support", "help", "tools", "bot",
];

fn is_valid_domain_host(host: &str) -> bool {
    let segs: Vec<&str> = host.split('.').collect();
    if segs.len() < 2 {
        return false;
    }
    if segs.iter().any(|s| {
        s.is_empty()
            || s.starts_with('-')
            || s.ends_with('-')
            || !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    }) {
        return false;
    }
    let Some(last) = segs.last() else {
        return false;
    };
    let last_low = last.to_ascii_lowercase();
    if !WEB_TLDS.contains(&last_low.as_str()) {
        return false;
    }
    // Require at least one ASCII letter before the final dot so decimals (`2.5`, `150.000`) never match
    segs[..segs.len() - 1]
        .iter()
        .any(|s| s.chars().any(|c| c.is_ascii_alphabetic()))
}

fn scan_url_end(bytes: &[u8], start: usize) -> usize {
    let mut end = start;
    while end < bytes.len() {
        let b = bytes[end];
        if b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'.' | b'_' | b'/' | b'?' | b'=' | b'&' | b'%' | b'#' | b'~' | b'+' | b':' | b'@' | b';' | b','
            )
        {
            end += 1;
        } else {
            break;
        }
    }
    while end > start
        && matches!(
            bytes[end - 1],
            b'.' | b',' | b')' | b']' | b'>' | b'"' | b'\'' | b'!' | b'?' | b':' | b';'
        )
    {
        end -= 1;
    }
    end
}

fn strip_links_on_line(line: &str) -> (String, bool) {
    let lower = line.to_ascii_lowercase();
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut had_link = false;
    let mut i = 0usize;

    while i < line.len() {
        // 1. Preserve emails (`user@domain.tld`) and standalone email/handle tokens (`@gmail.com`, `@kim12ad`)
        if bytes[i] == b'@' {
            out.push('@');
            i += 1;
            while i < line.len()
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'.' | b'-' | b'_'))
            {
                out.push(bytes[i] as char);
                i += 1;
            }
            continue;
        }

        // 2. Strip explicit `https://...`, `http://...`, `www....`
        let rest_low = &lower[i..];
        let explicit_pref = if rest_low.starts_with("https://") {
            Some(8)
        } else if rest_low.starts_with("http://") {
            Some(7)
        } else if rest_low.starts_with("www.")
            && (i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || matches!(bytes[i - 1], b'.' | b'-' | b'_' | b'@')))
        {
            Some(4)
        } else {
            None
        };

        if let Some(plen) = explicit_pref {
            let end = scan_url_end(bytes, i + plen);
            had_link = true;
            i = end;
            continue;
        }

        // 3. Strip bare domains (`renewgpt.online/`, `driftz.net`, `adobe.com/profile`, `g.co/yourfamily`)
        let at_token_start = i == 0
            || !(bytes[i - 1].is_ascii_alphanumeric()
                || matches!(bytes[i - 1], b'.' | b'-' | b'_' | b'@'));
        if at_token_start && bytes[i].is_ascii_alphanumeric() {
            let mut host_end = i;
            while host_end < line.len()
                && (bytes[host_end].is_ascii_alphanumeric()
                    || matches!(bytes[host_end], b'.' | b'-'))
            {
                host_end += 1;
            }
            // Trim trailing dots/hyphens from host candidate
            let mut clean_host_end = host_end;
            while clean_host_end > i
                && matches!(bytes[clean_host_end - 1], b'.' | b'-')
            {
                clean_host_end -= 1;
            }

            let followed_by_at = host_end < line.len() && bytes[host_end] == b'@';
            if !followed_by_at && clean_host_end > i {
                let host_candidate = &line[i..clean_host_end];
                if is_valid_domain_host(host_candidate) {
                    let mut url_end = clean_host_end;
                    // Consume optional `/path...`, `?query...`, or `#fragment...`
                    if url_end < line.len()
                        && matches!(bytes[url_end], b'/' | b'?' | b'#')
                    {
                        url_end = scan_url_end(bytes, url_end);
                    }
                    had_link = true;
                    i = url_end;
                    continue;
                }
            }
        }

        let ch = line[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }

    (out, had_link)
}

/// Remove ALL external websites, URLs, and bare domain links from catalog product text
/// (names, descriptions, categories, maintenance notes), while:
/// - Rewriting external Telegram `@username` / `t.me/...` handles to `support_handle` (`@kim12ad`),
/// - Preserving real emails (`customer@gmail.com`) and email domains (`@gmail.com`),
/// - Preserving numeric version/price strings (`2.5`, `150.000`).
pub fn sanitize_product_text(input: &str, support_handle: &str) -> String {
    let uname = normalize_support_username(support_handle);
    let target_url = format!("https://t.me/{uname}");
    let target_at = format!("@{uname}");

    // Normalize external TG links/handles to `@kim12ad` first so our own support handle stays intact
    let tg_sanitized = sanitize_telegram_handles(input, support_handle).replace(&target_url, &target_at);

    let mut cleaned_lines: Vec<String> = Vec::new();
    let mut prev_blank = false;

    for raw_line in tg_sanitized.lines() {
        let (stripped, had_link) = strip_links_on_line(raw_line);
        // Collapse repeated spaces/tabs inside the line
        let mut collapsed = String::with_capacity(stripped.len());
        let mut last_ws = false;
        for ch in stripped.chars() {
            if ch == ' ' || ch == '\t' {
                if !last_ws {
                    collapsed.push(' ');
                    last_ws = true;
                }
            } else {
                collapsed.push(ch);
                last_ws = false;
            }
        }
        let mut clean_line = collapsed.trim().to_string();
        if had_link {
            clean_line = clean_line
                .replace("()", "")
                .replace("[]", "")
                .trim()
                .to_string();
            let trimmed_punct = clean_line.trim_matches(|c: char| {
                matches!(c, ':' | '-' | '•' | '·' | '|' | ',' | ';' | '(' | ')' | '[' | ']')
                    || c.is_whitespace()
            });
            if trimmed_punct.is_empty()
                || clean_line.ends_with(':')
                || clean_line.ends_with('-')
                || clean_line.ends_with('→')
                || clean_line.ends_with("=>")
            {
                continue;
            }
        }

        if clean_line.is_empty() {
            if !cleaned_lines.is_empty() && !prev_blank {
                cleaned_lines.push(String::new());
                prev_blank = true;
            }
        } else {
            cleaned_lines.push(clean_line);
            prev_blank = false;
        }
    }

    while cleaned_lines.last().map(|s| s.is_empty()).unwrap_or(false) {
        cleaned_lines.pop();
    }

    cleaned_lines.join("\n")
}

/// Strip external URLs/domains AND format `@kim12ad` as clickable Telegram HTML link.
pub fn format_safe_product_html(input: &str, support_handle: &str) -> String {
    let cleaned = sanitize_product_text(input, support_handle);
    format_safe_telegram_html(&cleaned, support_handle)
}

pub fn welcome_message(
    full_name: &str,
    balance_vnd: i64,
    ref_link: &str,
    reward_vnd: i64,
    referred_bonus_vnd: i64,
    min_first_deposit_vnd: i64,
    support_handle: &str,
) -> String {
    let friend_bonus_line = if referred_bonus_vnd > 0 {
        format!(
            "\n<i>• Bạn bè được mời cũng nhận ngay <b>{} đ</b> thưởng vào ví khi hoàn tất lần nạp đầu tiên!</i>",
            format_vnd(referred_bonus_vnd)
        )
    } else {
        String::new()
    };

    format!(
        "👋 Xin chào <b>{}</b>!\n\n\
         🛍️ Chào mừng bạn đến với hệ thống <b>cửa hàng sản phẩm số &amp; dịch vụ nâng cấp chính chủ</b> tự động 24/7.\n\n\
         💰 Số dư ví hiện tại: <b>{} đ</b>\n\
         🎁 <b>Chương trình mời bạn bè:</b>\n\
         <code>{}</code>\n\
         <i>• Bạn nhận ngay <b>{} đ</b> khi bạn bè đăng ký qua link và bắt buộc nạp tiền lần đầu (tối thiểu {} đ).</i>{}\n\n\
         🛟 Hỗ trợ: {}\n\
         👇 Bấm nút <b>🛍️ Sản phẩm</b> bên dưới (hoặc gõ /shop) để xem toàn bộ sản phẩm!",
        escape_html(full_name),
        format_vnd(balance_vnd),
        escape_html(ref_link),
        format_vnd(reward_vnd),
        format_vnd(min_first_deposit_vnd),
        friend_bonus_line,
        render_support_link_html(support_handle),
    )
}

pub fn referral_dashboard_message(
    ref_link: &str,
    reward_vnd: i64,
    referred_bonus_vnd: i64,
    min_first_deposit_vnd: i64,
    summary: &crate::services::referral_service::ReferralSummary,
) -> String {
    let mut friend_list = String::new();
    if summary.recent_friends.is_empty() {
        friend_list.push_str("<i>Chưa có bạn bè nào tham gia qua link của bạn.</i>");
    } else {
        for (idx, f) in summary.recent_friends.iter().enumerate() {
            let status_txt = if f.status == "REWARDED" {
                format!("✅ Đã nhận <b>+{} đ</b>", format_vnd(f.reward_vnd))
            } else {
                "⏳ Chờ nạp lần đầu".to_string()
            };
            friend_list.push_str(&format!(
                "{}. <b>{}</b> — {}\n",
                idx + 1,
                escape_html(&f.full_name),
                status_txt
            ));
        }
    }

    let friend_bonus_txt = if referred_bonus_vnd > 0 {
        format!("\n• Người được mời nhận: <b>+{} đ</b>", format_vnd(referred_bonus_vnd))
    } else {
        String::new()
    };

    format!(
        "🎁 <b>MỜI BẠN BÈ &amp; THỐNG KÊ TIỀN THƯỞNG</b>\n\n\
         🔗 <b>Link giới thiệu của bạn (chạm để copy):</b>\n\
         <code>{}</code>\n\n\
         📌 <b>Chính sách thưởng hiện tại:</b>\n\
         • Bạn (người mời) nhận: <b>+{} đ</b>{}\n\
         • Điều kiện: Bạn bè bắt buộc nạp tiền lần đầu tối thiểu <b>{} đ</b>.\n\n\
         📊 <b>Thống kê của bạn:</b>\n\
         • 👥 Tổng số người đã mời: <b>{} người</b>\n\
         • ✅ Đã nạp lần đầu (đã thưởng): <b>{} người</b>\n\
         • ⏳ Đang chờ nạp lần đầu: <b>{} người</b>\n\
         • 💰 Tổng tiền thưởng đã nhận: <b>{} đ</b>\n\n\
         📋 <b>Danh sách bạn bè đã mời gần nhất:</b>\n{}",
        escape_html(ref_link),
        format_vnd(reward_vnd),
        friend_bonus_txt,
        format_vnd(min_first_deposit_vnd),
        summary.total_invited,
        summary.rewarded_count,
        summary.pending_count,
        format_vnd(summary.total_earned_vnd),
        friend_list.trim_end(),
    )
}

pub fn gemini_plan_card(plan: &GeminiPlan, guide_url: &str, support_handle: &str) -> String {
    let maintenance_line = if plan.is_maintenance {
        "🔧 Trạng thái: <b>Đang bảo trì</b>\n"
    } else {
        ""
    };
    let timing_tag = if plan.form_mode == "none" {
        ""
    } else if plan.form_timing == "after_buy" {
        " <i>(Thanh toán trước → Gửi sau khi mua)</i>"
    } else {
        " <i>(Nhập trước khi mua)</i>"
    };
    let form_req_line = match plan.form_mode.as_str() {
        "email_only" => format!("📝 Yêu cầu khi mua: <b>Chỉ cần nhập Email</b>{timing_tag}\n"),
        "custom_note" => format!("📝 Yêu cầu khi mua: <b>Điền thông tin theo yêu cầu</b>{timing_tag}\n"),
        "none" => "📝 Yêu cầu khi mua: <b>Không cần điền form — thanh toán ngay</b>\n".to_string(),
        _ => format!("📝 Yêu cầu khi mua: <b>Mail | Pass | 2FA</b>{timing_tag}\n"),
    };
    let guide_line = if plan.form_mode == "mail_pass_2fa" {
        format!(
            "\n- Hướng dẫn đóng HSTT &amp; gắn 2FA: <a href=\"{}\">Xem trang hướng dẫn chi tiết tại đây</a>",
            escape_html(guide_url)
        )
    } else {
        String::new()
    };

    let icon = crate::services::partner_shop_service::resolve_product_emoji(&plan.name, None, None);
    let hot_banner = if !plan.is_maintenance
        && plan.available_stock > 0
        && crate::services::partner_shop_service::is_gemini_brand(&plan.name)
    {
        "✨🔥 <b>SẢN PHẨM NỔI BẬT — BÁN CHẠY NHẤT</b> 🔥✨\n"
    } else {
        ""
    };

    format!(
        "{hot_banner}{icon} <b>{}</b>\n\
         {}{}💸 Giá: <b>{} đ</b>\n\
         📦 Tồn kho: <b>{} tài khoản</b>\n\
         📊 Đã bán: <b>{} tài khoản</b>\n\n\
         <blockquote>✏️ <b>Mô tả:</b>\n\
         {}{}</blockquote>\n\n\
         ‼️ Vui lòng đọc kỹ tiêu đề sản phẩm &amp; mô tả trước khi mua hàng.\n\
         Chỉ hỗ trợ refund với những đơn hàng lỗi.\n\
         Hỗ trợ: {}",
        format_safe_product_html(&plan.name, support_handle),
        maintenance_line,
        form_req_line,
        format_vnd(plan.price_vnd),
        plan.available_stock,
        plan.sold_count,
        format_safe_product_html(&plan.description_note, support_handle),
        guide_line,
        render_support_link_html(support_handle)
    )
}

pub fn plan_maintenance_message(plan: &GeminiPlan) -> String {
    let note = if plan.maintenance_note.trim().is_empty() {
        "Vui lòng thử lại sau."
    } else {
        plan.maintenance_note.trim()
    };
    format!(
        "🔧 <b>{} đang bảo trì</b>\n\
         ══════════════════════════\n\n\
         {}",
        escape_html(&plan.name),
        format_safe_product_html(note, "@kim12ad"),
    )
}

pub fn referral_joined_notification(
    new_user_name: &str,
    reward_vnd: i64,
    min_first_deposit_vnd: i64,
) -> String {
    format!(
        "🎁 <b>Có người mới dùng mã giới thiệu của bạn!</b>\n\
         ==================================\n\
         👤 <b>{}</b> đã tham gia qua link của bạn.\n\
         ==================================\n\
         ⏳ Bạn sẽ nhận <b>{} đ</b> thưởng khi họ hoàn tất lần nạp tiền đầu tiên (tối thiểu {} đ).",
        escape_html(new_user_name),
        format_vnd(reward_vnd),
        format_vnd(min_first_deposit_vnd)
    )
}

pub fn vietqr_photo_caption(
    order_code: i64,
    amount_vnd: i64,
    description: &str,
    account_number: Option<&str>,
    account_name: Option<&str>,
) -> String {
    let mut bank_lines = String::new();
    if let Some(acc) = account_number.filter(|s| !s.is_empty()) {
        bank_lines.push_str(&format!("\n• Số tài khoản: <code>{}</code>", escape_html(acc)));
    }
    if let Some(name) = account_name.filter(|s| !s.is_empty()) {
        bank_lines.push_str(&format!("\n• Chủ tài khoản: <b>{}</b>", escape_html(name)));
    }

    format!(
        "💳 <b>MÃ QR THANH TOÁN ĐƠN HÀNG (VIETQR)</b>\n\n\
         • Mã đơn thanh toán: <code>{}</code>\n\
         • Số tiền: <b>{} đ</b>\n\
         • Nội dung CK: <code>{}</code>{}\n\n\
         📱 Mở ứng dụng Ngân hàng và <b>quét trực tiếp mã QR phía trên</b>.\n\
         ⚡ Sau khi chuyển khoản, tiền sẽ tự động cộng vào ví sau <b>5–30 giây</b> (hoặc bấm <b>✅ Tôi đã thanh toán</b> để kiểm tra ngay)!",
        order_code,
        format_vnd(amount_vnd),
        escape_html(description),
        bank_lines
    )
}

pub fn restock_broadcast_message(plan: &GeminiPlan, added_qty: i32) -> String {
    let name = escape_html(&plan.name);
    format!(
        "📢 <b>HÀNG MỚI VỪA LÊN KHO</b>\n\
         ━━━━━━━━━━━━━━━━━━━━\n\n\
         ✨ <b>{name}</b>\n\n\
         📦 Sản phẩm: <b>{name}</b>\n\
         💵 Giá: <b>{}đ</b>\n\
         ✅ Vừa thêm: <b>{} tài khoản</b>\n\
         📊 Kho hiện tại: <b>{} tài khoản</b>",
        format_vnd(plan.price_vnd),
        added_qty,
        plan.available_stock,
    )
}

pub fn maintenance_started_broadcast_message(plan: &GeminiPlan) -> String {
    let name = escape_html(&plan.name);
    let note = if plan.maintenance_note.trim().is_empty() {
        "Vui lòng thử lại sau."
    } else {
        plan.maintenance_note.trim()
    };
    format!(
        "🔧 <b>THÔNG BÁO BẢO TRÌ DỊCH VỤ</b>\n\
         ══════════════════════════\n\n\
         📦 Sản phẩm: <b>{name}</b>\n\
         📝 Nội dung: {}\n\n\
         ⏳ Hệ thống sẽ thông báo ngay khi dịch vụ hoạt động trở lại. Cảm ơn bạn đã thông cảm!",
        escape_html(note),
    )
}

pub fn maintenance_ended_broadcast_message(plan: &GeminiPlan) -> String {
    let name = escape_html(&plan.name);
    format!(
        "✅ <b>DỊCH VỤ ĐÃ BẢO TRÌ XONG &amp; MỞ BÁN LẠI</b>\n\
         ══════════════════════════\n\n\
         📦 Sản phẩm: <b>{name}</b>\n\
         💵 Giá: <b>{}đ</b>\n\
         📊 Kho hiện tại: <b>{} tài khoản</b>\n\n\
         🚀 Bạn đã có thể đặt đơn ngay bây giờ!",
        format_vnd(plan.price_vnd),
        plan.available_stock,
    )
}

pub fn partner_product_card(product: &PartnerProduct, support_handle: &str) -> String {
    let icon = crate::services::partner_shop_service::resolve_product_emoji(
        &product.name,
        product.category_name.as_deref(),
        Some(&product.emoji),
    );
    let is_gem = !product.is_maintenance
        && product.stock > 0
        && (crate::services::partner_shop_service::is_gemini_brand(&product.name)
            || product
                .category_name
                .as_deref()
                .map(crate::services::partner_shop_service::is_gemini_brand)
                .unwrap_or(false));
    let hot_banner = if is_gem {
        "✨🔥 <b>SẢN PHẨM NỔI BẬT — BÁN CHẠY NHẤT</b> 🔥✨\n"
    } else {
        ""
    };
    let maint_line = if product.is_maintenance {
        "🔧 Trạng thái: <b>Đang bảo trì</b>\n"
    } else {
        ""
    };
    let cat_line = product
        .category_name
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|c| format!("📂 Danh mục: <b>{}</b>\n", format_safe_product_html(c, support_handle)))
        .unwrap_or_default();
    let desc_block = if product.description.trim().is_empty() {
        "Giao tài khoản / key tự động ngay lập tức sau khi thanh toán.".to_string()
    } else {
        let cleaned_desc = format_safe_product_html(product.description.trim(), support_handle);
        if cleaned_desc.is_empty() {
            "Xử lý nhanh chóng &amp; bảo mật 24/7.".to_string()
        } else {
            cleaned_desc
        }
    };
    let type_label = if product.product_type.eq_ignore_ascii_case("key") {
        "Key kích hoạt"
    } else if product.form_mode == "email_only" {
        "Nâng cấp chính chủ theo Email"
    } else if product.form_mode == "mail_pass_2fa" || product.form_mode == "custom_note" {
        "Nâng cấp chính chủ theo yêu cầu"
    } else {
        "Tài khoản giao tự động"
    };
    let label_note = if product.custom_field_label.trim().is_empty() {
        String::new()
    } else {
        format!(
            " (<i>{}</i>)",
            escape_html(product.custom_field_label.trim())
        )
    };
    let timing_tag = if product.form_mode == "none" {
        ""
    } else if product.form_timing == "after_buy" {
        " <i>(Thanh toán trước → Gửi sau khi mua)</i>"
    } else {
        " <i>(Nhập trước khi mua)</i>"
    };
    let form_req_line = match product.form_mode.as_str() {
        "email_only" => format!("📝 Yêu cầu khi mua: <b>Chỉ cần nhập Email</b>{label_note}{timing_tag}\n"),
        "mail_pass_2fa" => format!(
            "📝 Yêu cầu khi mua: <b>Nhập Email | Mật khẩu | 2FA</b>{label_note}{timing_tag}\n"
        ),
        "custom_note" => {
            format!("📝 Yêu cầu khi mua: <b>Điền thông tin theo hướng dẫn</b>{label_note}{timing_tag}\n")
        }
        _ => "📝 Yêu cầu khi mua: <b>Không cần nhập form — mua &amp; nhận ngay</b>\n".to_string(),
    };

    format!(
        "{hot_banner}{icon} <b>{}</b>\n\
         {cat_line}{maint_line}🏷️ Loại: <b>{type_label}</b>\n\
         {form_req_line}💸 Giá bán: <b>{} đ</b>\n\
         📦 Tồn kho: <b>{} sản phẩm</b>\n\
         📊 Đã bán: <b>{}</b>\n\n\
         <blockquote>✏️ <b>Mô tả:</b>\n\
         {desc_block}</blockquote>\n\n\
         ⚡ Xử lý nhanh chóng &amp; bảo mật 24/7.\n\
         🛟 Hỗ trợ: {}",
        format_safe_product_html(&product.name, support_handle),
        format_vnd(product.sell_price_vnd),
        product.stock,
        product.sold_count,
        render_support_link_html(support_handle),
    )
}

pub fn partner_product_maintenance_message(product: &PartnerProduct) -> String {
    let note = if product.maintenance_note.trim().is_empty() {
        "Vui lòng thử lại sau."
    } else {
        product.maintenance_note.trim()
    };
    format!(
        "🔧 <b>{} đang bảo trì</b>\n\
         ══════════════════════════\n\n\
         {}",
        escape_html(&product.name),
        escape_html(note),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_telegram_handles_replaces_external_but_keeps_emails() {
        let raw = "Liên hệ @other_shop hoặc https://t.me/other_admin_bot?start=123 hoặc t.me/partner_grp.\n\
                   Gửi email customer1@gmail.com (đuôi @gmail.com) về cho @support_cu!";
        let cleaned = sanitize_telegram_handles(raw, "@kim12ad");
        assert!(cleaned.contains("Liên hệ @kim12ad"));
        assert!(cleaned.contains("https://t.me/kim12ad"));
        assert!(cleaned.contains("customer1@gmail.com"));
        assert!(cleaned.contains("đuôi @gmail.com"));
        assert!(cleaned.contains("cho @kim12ad!"));
        assert!(!cleaned.contains("other_shop"));
        assert!(!cleaned.contains("other_admin_bot"));
        assert!(!cleaned.contains("partner_grp"));
        assert!(!cleaned.contains("support_cu"));
    }

    #[test]
    fn test_format_safe_telegram_html_creates_clickable_support_links() {
        let html = format_safe_telegram_html("Ib @other_admin hoặc t.me/other_channel", "@kim12ad");
        assert_eq!(
            html,
            "Ib <a href=\"https://t.me/kim12ad\">@kim12ad</a> hoặc <a href=\"https://t.me/kim12ad\">@kim12ad</a>"
        );
    }

    #[test]
    fn test_sanitize_product_text_strips_urls_and_bare_domains() {
        let raw = "Gói Gemini Pro 150.000 đ (Seedance 2.5/2.0)\n\
web nâng: https://renewgpt.online/\n\
Video hd nâng, bên mình không hỗ trợ nâng hộ, khách tự xem và thao tác: https://www.youtube.com/watch?v=2v-vqxvYa7o\n\
Truy cập driftz.net hoặc adobe.com/profile và g.co/yourfamily.\n\
Gửi mail first.last@gmail.com (đuôi @gmail.com) cho @other_shop hoặc t.me/other_bot!";
        let cleaned = sanitize_product_text(raw, "@kim12ad");
        assert!(!cleaned.contains("renewgpt.online"));
        assert!(!cleaned.contains("youtube.com"));
        assert!(!cleaned.contains("web nâng:"));
        assert!(!cleaned.contains("Video hd nâng"));
        assert!(!cleaned.contains("driftz.net"));
        assert!(!cleaned.contains("adobe.com"));
        assert!(!cleaned.contains("g.co"));
        assert!(!cleaned.contains("other_shop"));
        assert!(!cleaned.contains("other_bot"));
        assert!(cleaned.contains("150.000 đ"));
        assert!(cleaned.contains("Seedance 2.5/2.0"));
        assert!(cleaned.contains("first.last@gmail.com"));
        assert!(cleaned.contains("đuôi @gmail.com"));
        assert!(cleaned.contains("@kim12ad"));
    }
}
