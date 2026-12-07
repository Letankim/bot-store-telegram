use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct ActivationOrder {
    pub id: Uuid,
    pub order_code: String,
    pub user_id: Uuid,
    pub plan_id: Uuid,
    pub price_paid_vnd: i64,
    pub gmail_masked: String,
    #[serde(skip_serializing)]
    pub credentials_encrypted: Vec<u8>,
    #[serde(skip_serializing)]
    pub nonce: Vec<u8>,
    pub status: String,
    pub awaiting_customer_input: bool,
    pub input_request_mode: String,
    pub input_request_fields: String,
    pub input_request_note: String,
    pub input_request_required: bool,
    pub delivery_image_url: String,
    pub admin_note: Option<String>,
    pub external_job_id: Option<i64>,
    pub external_status: Option<String>,
    pub external_step: Option<String>,
    pub external_result: Option<String>,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}

/// Validated & normalized credentials formatted strictly as:
/// `customer1@gmail.com | abcxyz | ydwx xcpo 4q4q zye5 fdpt ti3w ungl mggl`
/// or with optional 2-3 backup codes (8 digits each):
/// `customer1@gmail.com | abcxyz | ydwx xcpo 4q4q zye5 fdpt ti3w ungl mggl | 12345678,98765432`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedCredentials {
    pub email: String,
    pub password: String,
    pub two_fa_secret: String,
    pub two_fa_compact_upper: String,
    pub backup_codes: Vec<String>,
    pub formatted_line: String,
    pub gmail_masked: String,
}

impl NormalizedCredentials {
    pub fn build(
        email: &str,
        password: &str,
        two_fa_raw: &str,
        backup_codes_raw: Option<&[String]>,
    ) -> Result<Self, AppError> {
        let email_clean = email.trim().to_lowercase();
        if !email_clean.contains('@')
            || !email_clean.ends_with("@gmail.com")
            || email_clean.len() < 12
            || email_clean.contains(' ')
            || email_clean.contains('|')
        {
            return Err(AppError::Validation(
                "Địa chỉ email phải là Gmail hợp lệ (ví dụ: customer1@gmail.com).".to_string(),
            ));
        }

        let password_clean = password.trim().to_string();
        if password_clean.is_empty() || password_clean.contains('|') {
            return Err(AppError::Validation(
                "Mật khẩu Gmail không được để trống và không chứa ký tự '|'.".to_string(),
            ));
        }

        let two_fa_clean: String = two_fa_raw
            .trim()
            .to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect();

        let is_valid_base32 = !two_fa_clean.is_empty()
            && two_fa_clean.len() >= 16
            && two_fa_clean.len() <= 64
            && two_fa_clean
                .chars()
                .all(|c| c.is_ascii_lowercase() || ('2'..='7').contains(&c));

        if !is_valid_base32 {
            return Err(AppError::Validation(
                "Mã 2FA phải là chuỗi khóa thiết lập Base32 (16-32 ký tự chữ a-z và số 2-7, ví dụ: ydwx xcpo 4q4q zye5 fdpt ti3w ungl mggl), không phải mã 6 số.".to_string(),
            ));
        }

        let mut backup_codes = Vec::new();
        if let Some(raw_list) = backup_codes_raw {
            for item in raw_list {
                for sub in item.split([',', '\n', ';']) {
                    let trimmed = sub.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    // Google displays 8-digit backup codes as `1234 5678` — strip spaces/hyphens
                    let digits: String = trimmed
                        .chars()
                        .filter(|c| !c.is_whitespace() && *c != '-')
                        .collect();
                    if digits.len() != 8 || !digits.chars().all(|c| c.is_ascii_digit()) {
                        return Err(AppError::Validation(
                            "Mỗi Backup Code phải gồm đúng 8 chữ số (ví dụ: 12345678).".to_string(),
                        ));
                    }
                    backup_codes.push(digits);
                }
            }
        }

        if !backup_codes.is_empty() && !(2..=3).contains(&backup_codes.len()) {
            return Err(AppError::Validation(
                "Nếu nhập Backup Codes, vui lòng nhập từ 2 đến 3 mã (mỗi mã đúng 8 chữ số)."
                    .to_string(),
            ));
        }

        let grouped_2fa = two_fa_clean
            .as_bytes()
            .chunks(4)
            .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
            .collect::<Vec<_>>()
            .join(" ");

        let formatted_line = if backup_codes.is_empty() {
            format!("{email_clean} | {password_clean} | {grouped_2fa}")
        } else {
            format!(
                "{email_clean} | {password_clean} | {grouped_2fa} | {}",
                backup_codes.join(",")
            )
        };
        let gmail_masked = mask_gmail(&email_clean);

        Ok(Self {
            email: email_clean,
            password: password_clean,
            two_fa_secret: grouped_2fa,
            two_fa_compact_upper: two_fa_clean.to_uppercase(),
            backup_codes,
            formatted_line,
            gmail_masked,
        })
    }

    /// Build validated order input according to the product's configured `form_mode`:
    /// - `"mail_pass_2fa"`: strict Gmail | Password | 32-char Base32 2FA (+ optional Backup Codes)
    /// - `"email_only"`: only a valid email address (any domain, e.g. invite Family/Canva/ChatGPT)
    /// - `"custom_note"`: a single custom text input (username, link, note, etc.)
    /// - `"none"`: no form fields required (instant direct purchase)
    pub fn build_for_form_mode(
        form_mode: &str,
        email: &str,
        password: &str,
        two_fa_raw: &str,
        backup_codes_raw: Option<&[String]>,
        custom_input: Option<&str>,
    ) -> Result<Self, AppError> {
        match form_mode {
            "email_only" => {
                let raw = if !email.trim().is_empty() {
                    email.trim()
                } else {
                    custom_input.unwrap_or("").trim()
                };
                let email_clean = raw.to_lowercase();
                let valid = email_clean.len() >= 5
                    && email_clean.len() <= 250
                    && !email_clean.contains(char::is_whitespace)
                    && !email_clean.contains('|')
                    && email_clean
                        .split_once('@')
                        .map(|(l, d)| !l.is_empty() && d.contains('.') && !d.starts_with('.') && !d.ends_with('.'))
                        .unwrap_or(false);
                if !valid {
                    return Err(AppError::Validation(
                        "Vui lòng nhập địa chỉ email hợp lệ (ví dụ: tenban@gmail.com).".to_string(),
                    ));
                }
                let gmail_masked = mask_gmail(&email_clean);
                Ok(Self {
                    email: email_clean.clone(),
                    password: String::new(),
                    two_fa_secret: String::new(),
                    two_fa_compact_upper: String::new(),
                    backup_codes: Vec::new(),
                    formatted_line: email_clean,
                    gmail_masked,
                })
            }
            "custom_note" => {
                let raw = custom_input
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| email.trim());
                if raw.is_empty() || raw.len() > 500 {
                    return Err(AppError::Validation(
                        "Vui lòng nhập thông tin theo yêu cầu (từ 1 đến 500 ký tự).".to_string(),
                    ));
                }
                let preview: String = raw.chars().take(48).collect();
                let gmail_masked = if raw.chars().count() > 48 {
                    format!("{preview}...")
                } else {
                    preview
                };
                Ok(Self {
                    email: String::new(),
                    password: String::new(),
                    two_fa_secret: String::new(),
                    two_fa_compact_upper: String::new(),
                    backup_codes: Vec::new(),
                    formatted_line: raw.to_string(),
                    gmail_masked,
                })
            }
            "none" => Ok(Self {
                email: String::new(),
                password: String::new(),
                two_fa_secret: String::new(),
                two_fa_compact_upper: String::new(),
                backup_codes: Vec::new(),
                formatted_line: "Không yêu cầu thông tin (mua trực tiếp)".to_string(),
                gmail_masked: "Mua trực tiếp".to_string(),
            }),
            _ => Self::build(email, password, two_fa_raw, backup_codes_raw),
        }
    }

    /// Parse back a decrypted line `email | pass | 2fa [| code1,code2]`.
    pub fn parse_formatted(line: &str) -> Result<Self, AppError> {
        let parts: Vec<&str> = line.split('|').map(str::trim).collect();
        if parts.len() < 3 {
            return Err(AppError::Validation(
                "Dữ liệu tài khoản không đúng định dạng email | pass | 2fa".to_string(),
            ));
        }
        // Only parse part[3] as backup codes if it doesn't contain '@' (backward compatible with legacy recovery_email rows)
        let backup_list: Option<Vec<String>> = parts
            .get(3)
            .copied()
            .filter(|s| !s.is_empty() && !s.contains('@'))
            .map(|s| vec![s.to_string()]);
        Self::build(parts[0], parts[1], parts[2], backup_list.as_deref())
    }
}

pub fn mask_gmail(email: &str) -> String {
    let Some((local, domain)) = email.split_once('@') else {
        return "***".to_string();
    };
    let chars: Vec<char> = local.chars().collect();
    if chars.len() <= 3 {
        format!("***@{domain}")
    } else {
        let prefix: String = chars.iter().take(3).collect();
        let suffix: String = chars.iter().skip(chars.len() - 1).collect();
        format!("{prefix}***{suffix}@{domain}")
    }
}

pub const ALLOWED_INPUT_REQUEST_FIELDS: &[&str] = &[
    "email",
    "password",
    "authenticator",
    "backup_codes",
    "custom_note",
];

fn normalize_field_alias(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "email" | "mail" | "gmail" => Some("email"),
        "password" | "pass" | "mat_khau" => Some("password"),
        "authenticator" | "2fa" | "two_fa" | "otp" | "totp" => Some("authenticator"),
        "backup_codes" | "backup" | "ma_du_phong" => Some("backup_codes"),
        "custom_note" | "note" | "ghi_chu" => Some("custom_note"),
        _ => None,
    }
}

/// Resolve canonical `(mode, ordered_fields, csv_fields)` from either explicit checkboxes (`fields`)
/// or preset `form_mode`. Reused identically by Server 1 and Server 2/3 orders.
pub fn normalize_input_request_config(
    mode: Option<&str>,
    fields: Option<&[String]>,
) -> Result<(String, Vec<String>, String), AppError> {
    let mut selected: Vec<String> = Vec::new();

    if let Some(raw_list) = fields {
        if !raw_list.is_empty() {
            let mut parsed: Vec<&'static str> = Vec::new();
            for item in raw_list {
                let canon = normalize_field_alias(item).ok_or_else(|| {
                    AppError::Validation(format!("Trường thông tin '{item}' không được hỗ trợ."))
                })?;
                if !parsed.contains(&canon) {
                    parsed.push(canon);
                }
            }
            for &canon in ALLOWED_INPUT_REQUEST_FIELDS {
                if parsed.contains(&canon) {
                    selected.push(canon.to_string());
                }
            }
        }
    }

    if selected.is_empty() {
        let preset_mode = mode.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("mail_pass_2fa");
        selected = match preset_mode {
            "mail_pass_2fa" => vec!["email".into(), "password".into(), "authenticator".into()],
            "email_pass" => vec!["email".into(), "password".into()],
            "email_only" => vec!["email".into()],
            "authenticator_only" => vec!["authenticator".into()],
            "custom_note" => vec!["custom_note".into()],
            other => {
                return Err(AppError::Validation(format!(
                    "Chế độ form '{other}' không hợp lệ. Vui lòng chọn ít nhất 1 trường nhập."
                )));
            }
        };
    }

    let derived_mode = match selected
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["email", "password", "authenticator"] => "mail_pass_2fa",
        ["email", "password"] => "email_pass",
        ["email"] => "email_only",
        ["authenticator"] => "authenticator_only",
        ["custom_note"] => "custom_note",
        _ => "custom_fields",
    };

    let csv = selected.join(",");
    Ok((derived_mode.to_string(), selected, csv))
}

pub fn parse_input_request_fields(csv: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(canon) = normalize_field_alias(part) {
            if !out.iter().any(|x| x == canon) {
                out.push(canon.to_string());
            }
        }
    }
    out
}

pub fn describe_requested_fields_vi(fields: &[String]) -> String {
    fields
        .iter()
        .map(|f| match f.as_str() {
            "email" => "Email",
            "password" => "Mật khẩu",
            "authenticator" => "Mã Authenticator / 2FA",
            "backup_codes" => "Mã dự phòng (Backup Codes)",
            "custom_note" => "Ghi chú thêm",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedRequestedInput {
    pub formatted_line: String,
    pub summary_email: Option<String>,
    pub masked_preview: String,
}

/// Validate and format customer submission strictly against the Admin-selected `fields`.
pub fn validate_and_format_requested_input(
    fields: &[String],
    email: &str,
    password: &str,
    authenticator: &str,
    backup_codes: Option<&[String]>,
    custom_note: &str,
) -> Result<ValidatedRequestedInput, AppError> {
    if fields.is_empty() {
        return Err(AppError::Validation(
            "Đơn hàng chưa cấu hình trường thông tin cần nhập.".to_string(),
        ));
    }

    let mut segments: Vec<String> = Vec::new();
    let mut summary_email: Option<String> = None;

    for field in fields {
        match field.as_str() {
            "email" => {
                let email_clean = email.trim().to_lowercase();
                let valid = email_clean.len() >= 5
                    && email_clean.len() <= 250
                    && !email_clean.contains(char::is_whitespace)
                    && !email_clean.contains('|')
                    && email_clean
                        .split_once('@')
                        .map(|(l, d)| {
                            !l.is_empty()
                                && d.contains('.')
                                && !d.starts_with('.')
                                && !d.ends_with('.')
                        })
                        .unwrap_or(false);
                if !valid {
                    return Err(AppError::Validation(
                        "Vui lòng nhập địa chỉ Email hợp lệ (ví dụ: tenban@gmail.com).".to_string(),
                    ));
                }
                summary_email = Some(email_clean.clone());
                segments.push(email_clean);
            }
            "password" => {
                let pass_clean = password.trim();
                if pass_clean.is_empty() || pass_clean.chars().count() > 200 || pass_clean.contains('|') {
                    return Err(AppError::Validation(
                        "Vui lòng nhập Mật khẩu hợp lệ (không để trống và không chứa ký tự '|').".to_string(),
                    ));
                }
                segments.push(pass_clean.to_string());
            }
            "authenticator" => {
                let raw_auth = authenticator.trim();
                let compact: String = raw_auth
                    .chars()
                    .filter(|c| !c.is_whitespace() && *c != '-')
                    .collect();
                if compact.len() < 4 || compact.len() > 128 || raw_auth.contains('|') {
                    return Err(AppError::Validation(
                        "Vui lòng nhập Mã Authenticator (6 số OTP hoặc khóa thiết lập 2FA 16–32 ký tự).".to_string(),
                    ));
                }
                let compact_lower = compact.to_ascii_lowercase();
                let is_base32_key = compact_lower.len() >= 16
                    && compact_lower
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || ('2'..='7').contains(&c));
                let formatted_auth = if is_base32_key {
                    compact_lower
                        .as_bytes()
                        .chunks(4)
                        .map(|ch| String::from_utf8_lossy(ch).into_owned())
                        .collect::<Vec<_>>()
                        .join(" ")
                } else {
                    raw_auth.to_string()
                };
                segments.push(formatted_auth);
            }
            "backup_codes" => {
                let joined = backup_codes
                    .map(|v| {
                        v.iter()
                            .map(String::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                let clean = joined.trim();
                if clean.is_empty() || clean.chars().count() > 250 || clean.contains('|') {
                    return Err(AppError::Validation(
                        "Vui lòng nhập Mã dự phòng (Backup Codes), mỗi mã cách nhau bằng dấu phẩy.".to_string(),
                    ));
                }
                segments.push(clean.to_string());
            }
            "custom_note" => {
                let clean = custom_note.trim();
                if clean.is_empty() || clean.chars().count() > 1000 {
                    return Err(AppError::Validation(
                        "Vui lòng nhập thông tin ghi chú theo yêu cầu của Admin (tối đa 1000 ký tự).".to_string(),
                    ));
                }
                if fields.len() == 1 {
                    segments.push(clean.to_string());
                } else {
                    segments.push(format!("Ghi chú: {clean}"));
                }
            }
            _ => {}
        }
    }

    let formatted_line = segments.join(" | ");
    let masked_preview = if let Some(ref em) = summary_email {
        mask_gmail(em)
    } else if fields.iter().any(|f| f == "authenticator") {
        "Đã gửi Authenticator".to_string()
    } else {
        "Đã gửi thông tin".to_string()
    };

    Ok(ValidatedRequestedInput {
        formatted_line,
        summary_email,
        masked_preview,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_credentials_exact_format() {
        let codes = vec!["1234 5678".to_string(), "98765432".to_string()];
        let res = NormalizedCredentials::build(
            "  Customer1@gmail.com ",
            " abcxyz ",
            "YDWX-XCPO 4q4q zye5 fdpt ti3w ungl mggl",
            Some(&codes),
        )
        .unwrap();

        assert_eq!(
            res.formatted_line,
            "customer1@gmail.com | abcxyz | ydwx xcpo 4q4q zye5 fdpt ti3w ungl mggl | 12345678,98765432"
        );
        assert_eq!(res.two_fa_compact_upper, "YDWXXCPO4Q4QZYE5FDPTTI3WUNGLMGGL");
        assert_eq!(res.backup_codes, vec!["12345678", "98765432"]);
        assert_eq!(res.gmail_masked, "cus***1@gmail.com");
    }

    #[test]
    fn test_reject_invalid_backup_code_count() {
        let one_code = vec!["12345678".to_string()];
        let err = NormalizedCredentials::build(
            "customer1@gmail.com",
            "abcxyz",
            "ydwx xcpo 4q4q zye5 fdpt ti3w ungl mggl",
            Some(&one_code),
        );
        assert!(err.is_err());
    }

    #[test]
    fn test_reject_six_digit_otp() {
        let err = NormalizedCredentials::build("customer1@gmail.com", "abcxyz", "123456", None);
        assert!(err.is_err());
    }

    #[test]
    fn test_dynamic_form_modes() {
        let email_only = NormalizedCredentials::build_for_form_mode(
            "email_only",
            "User@Company.com",
            "",
            "",
            None,
            None,
        )
        .unwrap();
        assert_eq!(email_only.formatted_line, "user@company.com");

        let custom = NormalizedCredentials::build_for_form_mode(
            "custom_note",
            "",
            "",
            "",
            None,
            Some("@my_canva_account"),
        )
        .unwrap();
        assert_eq!(custom.formatted_line, "@my_canva_account");

        let direct =
            NormalizedCredentials::build_for_form_mode("none", "", "", "", None, None).unwrap();
        assert_eq!(direct.gmail_masked, "Mua trực tiếp");
    }

    #[test]
    fn test_normalize_input_request_config_presets_and_custom() {
        let (mode, fields, csv) = normalize_input_request_config(
            None,
            Some(&[
                "authenticator".to_string(),
                "email".to_string(),
                "password".to_string(),
                "email".to_string(),
            ]),
        )
        .unwrap();
        assert_eq!(mode, "mail_pass_2fa");
        assert_eq!(fields, vec!["email", "password", "authenticator"]);
        assert_eq!(csv, "email,password,authenticator");

        let (mode2, fields2, csv2) =
            normalize_input_request_config(Some("email_pass"), None).unwrap();
        assert_eq!(mode2, "email_pass");
        assert_eq!(fields2, vec!["email", "password"]);
        assert_eq!(csv2, "email,password");

        let (mode3, fields3, csv3) = normalize_input_request_config(
            None,
            Some(&["email".to_string(), "authenticator".to_string()]),
        )
        .unwrap();
        assert_eq!(mode3, "custom_fields");
        assert_eq!(fields3, vec!["email", "authenticator"]);
        assert_eq!(csv3, "email,authenticator");

        assert!(normalize_input_request_config(Some("unknown"), None).is_err());
        assert!(
            normalize_input_request_config(None, Some(&["bad_field".to_string()])).is_err()
        );
    }

    #[test]
    fn test_validate_and_format_requested_input_variants() {
        let fields = vec![
            "email".to_string(),
            "password".to_string(),
            "authenticator".to_string(),
        ];
        // Accepts 32-char Base32 2FA key
        let res_key = validate_and_format_requested_input(
            &fields,
            "User@Gmail.com",
            "MyPass123",
            "YDWXXCPO4Q4QZYE5FDPTTI3WUNGLMGGL",
            None,
            "",
        )
        .unwrap();
        assert_eq!(
            res_key.formatted_line,
            "user@gmail.com | MyPass123 | ydwx xcpo 4q4q zye5 fdpt ti3w ungl mggl"
        );
        assert_eq!(res_key.summary_email.as_deref(), Some("user@gmail.com"));

        // Accepts 6-digit Authenticator OTP too
        let res_otp = validate_and_format_requested_input(
            &fields,
            "user@gmail.com",
            "MyPass123",
            "482910",
            None,
            "",
        )
        .unwrap();
        assert_eq!(res_otp.formatted_line, "user@gmail.com | MyPass123 | 482910");

        // Email + password only
        let ep = validate_and_format_requested_input(
            &["email".into(), "password".into()],
            "a@b.com",
            "secret",
            "",
            None,
            "",
        )
        .unwrap();
        assert_eq!(ep.formatted_line, "a@b.com | secret");

        // Rejects invalid email or missing password
        assert!(validate_and_format_requested_input(
            &["email".into(), "password".into()],
            "not-an-email",
            "secret",
            "",
            None,
            "",
        )
        .is_err());
        assert!(validate_and_format_requested_input(
            &["email".into(), "password".into()],
            "a@b.com",
            "  ",
            "",
            None,
            "",
        )
        .is_err());
    }
}
