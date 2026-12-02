use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Source2BalanceInfo {
    pub balance: i64,
    pub currency: String,
    pub connection_id: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source2Category {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub parent_name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub position: i32,
    #[serde(default)]
    pub product_count: i32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source2Product {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub price: serde_json::Value,
    #[serde(default)]
    pub available: Option<i32>,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub category_name: Option<String>,
    #[serde(default)]
    pub position: i32,
    #[serde(default)]
    pub delivery_mode: Option<String>,
    #[serde(default)]
    pub is_upgrade_account: bool,
    #[serde(default)]
    pub requires_customer_email: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Source2CatalogPayload {
    #[serde(default)]
    pub success: Option<bool>,
    #[serde(default)]
    pub categories: Vec<Source2Category>,
    #[serde(default)]
    pub products: Vec<Source2Product>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateOrderReq<'a> {
    product_id: &'a str,
    quantity: i32,
    client_order_code: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    customer_email: Option<&'a str>,
}

#[derive(Debug, Clone)]
pub struct Source2OrderOutcome {
    pub order_code: Option<String>,
    pub items: Vec<String>,
}

pub fn json_val_to_i64(v: &serde_json::Value) -> i64 {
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

fn normalize_base_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    // Ensure `/api/v1` base when someone inputs bare host `https://api.altivoxai.com`
    if trimmed.ends_with("/api/v1") {
        trimmed.to_string()
    } else if let Some(stripped) = trimmed.strip_suffix("/api") {
        format!("{stripped}/api/v1")
    } else {
        format!("{trimmed}/api/v1")
    }
}

/// Check Server 2 wallet balance (`GET {base_url}/internal-source/v1/balance`).
pub async fn fetch_balance(base_url: &str, api_key: &str) -> Result<Source2BalanceInfo, AppError> {
    if api_key.trim().is_empty() {
        return Err(AppError::Validation(
            "Chưa cấu hình API Key cho Server 2.".to_string(),
        ));
    }
    let root = normalize_base_url(base_url);
    let url = format!("{root}/internal-source/v1/balance");
    let resp = Client::new()
        .get(&url)
        .header("Accept", "application/json")
        .header("X-Source-Api-Key", api_key.trim())
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| AppError::PaymentGateway(format!("Không thể kết nối API Server 2: {e}")))?;

    let status = resp.status();
    let val: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AppError::PaymentGateway(format!("Phản hồi số dư Server 2 không hợp lệ ({status}): {e}")))?;

    if val.get("success").and_then(|v| v.as_bool()) != Some(true) {
        let msg = val
            .get("message")
            .or_else(|| val.get("error"))
            .and_then(|v| v.as_str())
            .unwrap_or("API Key Server 2 không hợp lệ hoặc bị từ chối");
        return Err(AppError::PaymentGateway(msg.to_string()));
    }

    Ok(Source2BalanceInfo {
        balance: val.get("balance").map(json_val_to_i64).unwrap_or(0),
        currency: val
            .get("currency")
            .and_then(|v| v.as_str())
            .unwrap_or("VND")
            .to_string(),
        connection_id: val
            .get("connectionId")
            .and_then(|v| v.as_str())
            .map(ToString::to_string),
        updated_at: val
            .get("updatedAt")
            .and_then(|v| v.as_str())
            .map(ToString::to_string),
    })
}

/// Fetch categories & products catalog from Server 2 (`GET {base_url}/internal-source/v1/catalog`).
pub async fn fetch_catalog(
    base_url: &str,
    api_key: &str,
) -> Result<Source2CatalogPayload, AppError> {
    if api_key.trim().is_empty() {
        return Err(AppError::Validation(
            "Chưa cấu hình API Key cho Server 2.".to_string(),
        ));
    }
    let root = normalize_base_url(base_url);
    let url = format!("{root}/internal-source/v1/catalog");
    let resp = Client::new()
        .get(&url)
        .header("Accept", "application/json")
        .header("X-Source-Api-Key", api_key.trim())
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .map_err(|e| AppError::PaymentGateway(format!("Không thể tải danh mục Server 2: {e}")))?;

    let status = resp.status();
    let payload: Source2CatalogPayload = resp.json().await.map_err(|e| {
        AppError::PaymentGateway(format!("Dữ liệu danh mục Server 2 không hợp lệ ({status}): {e}"))
    })?;

    if payload.success == Some(false) || !status.is_success() {
        let msg = payload
            .message
            .or(payload.error)
            .unwrap_or_else(|| format!("API Server 2 trả về lỗi HTTP {status}"));
        return Err(AppError::PaymentGateway(msg));
    }

    Ok(payload)
}

/// Place an instant order on Server 2 (`POST {base_url}/internal-source/v1/orders`).
pub async fn create_order(
    base_url: &str,
    api_key: &str,
    product_id: &str,
    quantity: i32,
    client_order_code: &str,
    customer_email: Option<&str>,
) -> Result<Source2OrderOutcome, AppError> {
    if api_key.trim().is_empty() {
        return Err(AppError::Validation(
            "Chưa cấu hình API Key cho Server 2.".to_string(),
        ));
    }
    let root = normalize_base_url(base_url);
    let url = format!("{root}/internal-source/v1/orders");
    let body = CreateOrderReq {
        product_id,
        quantity,
        client_order_code,
        customer_email: customer_email.map(str::trim).filter(|s| !s.is_empty()),
    };

    let resp = Client::new()
        .post(&url)
        .header("Accept", "application/json")
        .header("X-Source-Api-Key", api_key.trim())
        .json(&body)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| AppError::PaymentGateway(format!("Lỗi kết nối đặt hàng Server 2: {e}")))?;

    let status = resp.status();
    let val: serde_json::Value = resp.json().await.map_err(|e| {
        AppError::PaymentGateway(format!("Phản hồi đặt hàng Server 2 không hợp lệ ({status}): {e}"))
    })?;

    parse_create_order_response(&val, status.is_success(), client_order_code)
}

fn parse_create_order_response(
    val: &serde_json::Value,
    http_ok: bool,
    client_order_code: &str,
) -> Result<Source2OrderOutcome, AppError> {
    let ok_flag = val.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
    if !http_ok || !ok_flag {
        let msg = val
            .get("message")
            .or_else(|| val.get("error"))
            .and_then(|v| v.as_str())
            .unwrap_or("Server 2 từ chối đơn mua (hết hàng hoặc số dư nguồn chưa đủ)");
        return Err(AppError::PaymentGateway(msg.to_string()));
    }

    let order_code = val
        .get("orderCode")
        .or_else(|| val.get("order_code"))
        .or_else(|| val.get("order").and_then(|o| o.get("orderCode")))
        .and_then(|v| v.as_str())
        .map(ToString::to_string);

    let mut items: Vec<String> = Vec::new();
    if let Some(delivered_text) = val
        .get("deliveredText")
        .or_else(|| val.get("delivered_text"))
        .and_then(|v| v.as_str())
    {
        for line in delivered_text.lines() {
            let clean = line.trim();
            if !clean.is_empty() {
                items.push(clean.to_string());
            }
        }
    }

    if items.is_empty() {
        if let Some(arr) = val.get("items").and_then(|v| v.as_array()) {
            for entry in arr {
                if let Some(s) = entry.as_str() {
                    if !s.trim().is_empty() {
                        items.push(s.trim().to_string());
                    }
                }
            }
        }
    }

    if items.is_empty() {
        if let Some(msg) = val.get("message").and_then(|v| v.as_str()) {
            if !msg.trim().is_empty() {
                items.push(msg.trim().to_string());
            }
        }
    }

    if items.is_empty() {
        let code_display = order_code.as_deref().unwrap_or(client_order_code);
        items.push(format!(
            "Đơn hàng đã được tiếp nhận xử lý thành công (Mã: {code_display})."
        ));
    }

    Ok(Source2OrderOutcome { order_code, items })
}

/// Fetch order details by upstream order code (`GET {base_url}/internal-source/v1/orders/{code}`).
pub async fn get_order_by_code(
    base_url: &str,
    api_key: &str,
    order_code: &str,
) -> Result<serde_json::Value, AppError> {
    if api_key.trim().is_empty() {
        return Err(AppError::Validation(
            "Chưa cấu hình API Key cho Server 2.".to_string(),
        ));
    }
    let root = normalize_base_url(base_url);
    let url = format!("{root}/internal-source/v1/orders/{}", order_code.trim());
    let resp = Client::new()
        .get(&url)
        .header("Accept", "application/json")
        .header("X-Source-Api-Key", api_key.trim())
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| AppError::PaymentGateway(format!("Không thể kiểm tra đơn Server 2: {e}")))?;

    let status = resp.status();
    let val: serde_json::Value = resp.json().await.map_err(|e| {
        AppError::PaymentGateway(format!("Phản hồi kiểm tra đơn Server 2 không hợp lệ ({status}): {e}"))
    })?;
    Ok(val)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deserialize_source2_catalog_payload() {
        let sample = r#"{
          "success": true,
          "categories": [
            {
              "id": "cmqsvb45j03gzcabtk9akv9ro",
              "name": "CHATGPT",
              "parentId": null,
              "parentName": null,
              "path": ["CHATGPT"],
              "description": "BH theo chính sách",
              "icon": "ChatGPT",
              "position": 0,
              "productCount": 12
            }
          ],
          "products": [
            {
              "id": "cmqovuje82ak9cayewo3oao4d",
              "name": "Slot Gemini Pro + 5TB 1 năm",
              "description": "Add fam gmail chính chủ",
              "price": 300000,
              "available": 5,
              "categoryId": "cmqsvc7r503h9cabtuzpg28gw",
              "category": "GEMINI PRO",
              "categoryName": "GEMINI PRO",
              "position": 10,
              "deliveryMode": "add_mail",
              "isUpgradeAccount": true,
              "requiresCustomerEmail": false
            }
          ]
        }"#;
        let parsed: Source2CatalogPayload = serde_json::from_str(sample).unwrap();
        assert_eq!(parsed.categories.len(), 1);
        assert_eq!(parsed.products.len(), 1);
        assert_eq!(parsed.products[0].id, "cmqovuje82ak9cayewo3oao4d");
        assert_eq!(json_val_to_i64(&parsed.products[0].price), 300_000);
        assert_eq!(parsed.products[0].available, Some(5));
        assert_eq!(parsed.products[0].delivery_mode.as_deref(), Some("add_mail"));
    }

    #[test]
    fn test_parse_create_order_response_success_and_refund() {
        let ok_val: serde_json::Value = serde_json::from_str(
            r#"{"success":true,"orderCode":"SRC-20261202-ABCD","deliveredText":"acc1@gmail.com|pass1\nacc2@gmail.com|pass2"}"#,
        )
        .unwrap();
        let res = parse_create_order_response(&ok_val, true, "SP123").unwrap();
        assert_eq!(res.order_code.as_deref(), Some("SRC-20261202-ABCD"));
        assert_eq!(res.items, vec!["acc1@gmail.com|pass1", "acc2@gmail.com|pass2"]);

        let refund_val: serde_json::Value = serde_json::from_str(
            r#"{"success":false,"refunded":true,"message":"Out of stock"}"#,
        )
        .unwrap();
        let err = parse_create_order_response(&refund_val, true, "SP124").unwrap_err();
        assert!(err.to_string().contains("Out of stock"));
    }

    #[test]
    fn test_normalize_base_url_handles_variants() {
        assert_eq!(
            normalize_base_url("https://api.altivoxai.com"),
            "https://api.altivoxai.com/api/v1"
        );
        assert_eq!(
            normalize_base_url("https://api.altivoxai.com/api/v1/"),
            "https://api.altivoxai.com/api/v1"
        );
    }
}
