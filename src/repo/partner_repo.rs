use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    domain::partner_shop::{PartnerOrder, PartnerProduct},
    error::AppError,
};

pub async fn list_active_products(pool: &PgPool) -> Result<Vec<PartnerProduct>, AppError> {
    let rows = sqlx::query_as::<_, PartnerProduct>(
        "SELECT * FROM partner_products
         WHERE is_active = TRUE
         ORDER BY provider_code ASC, category_sort ASC,
                  CASE WHEN stock > 0 THEN 0 ELSE 1 END,
                  product_position ASC, external_id ASC, name ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_active_products_by_provider(
    pool: &PgPool,
    provider_code: &str,
) -> Result<Vec<PartnerProduct>, AppError> {
    let rows = sqlx::query_as::<_, PartnerProduct>(
        "SELECT * FROM partner_products
         WHERE provider_code = $1 AND is_active = TRUE
         ORDER BY category_sort ASC,
                  CASE WHEN stock > 0 THEN 0 ELSE 1 END,
                  product_position ASC, name ASC",
    )
    .bind(provider_code)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_all_products(pool: &PgPool) -> Result<Vec<PartnerProduct>, AppError> {
    let rows = sqlx::query_as::<_, PartnerProduct>(
        "SELECT * FROM partner_products
         ORDER BY provider_code ASC, category_sort ASC,
                  CASE WHEN stock > 0 THEN 0 ELSE 1 END,
                  product_position ASC, external_id ASC, name ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_all_products_by_provider(
    pool: &PgPool,
    provider_code: &str,
) -> Result<Vec<PartnerProduct>, AppError> {
    let rows = sqlx::query_as::<_, PartnerProduct>(
        "SELECT * FROM partner_products
         WHERE provider_code = $1
         ORDER BY category_sort ASC, product_position ASC, external_id ASC, name ASC",
    )
    .bind(provider_code)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn find_product_by_id(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<PartnerProduct>, AppError> {
    let row = sqlx::query_as::<_, PartnerProduct>("SELECT * FROM partner_products WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

pub async fn count_products(pool: &PgPool) -> Result<i64, AppError> {
    let row: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM partner_products")
        .fetch_one(pool)
        .await?;
    Ok(row.0)
}

pub async fn count_products_by_provider(
    pool: &PgPool,
    provider_code: &str,
) -> Result<i64, AppError> {
    let row: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM partner_products WHERE provider_code = $1")
            .bind(provider_code)
            .fetch_one(pool)
            .await?;
    Ok(row.0)
}

#[allow(clippy::too_many_arguments)]
pub async fn upsert_synced_product(
    pool: &PgPool,
    provider_code: &str,
    external_id: i64,
    external_key: &str,
    name: &str,
    description: &str,
    product_type: &str,
    emoji: &str,
    image_url: Option<&str>,
    category_id: Option<&str>,
    category_name: Option<&str>,
    category_emoji: Option<&str>,
    category_sort: i32,
    product_position: i32,
    delivery_mode: &str,
    is_upgrade_account: bool,
    requires_customer_email: bool,
    partner_price_vnd: i64,
    default_markup_vnd: i64,
    stock: i32,
) -> Result<PartnerProduct, AppError> {
    let sell_price_default = partner_price_vnd.saturating_add(default_markup_vnd);
    let initial_form_mode = if requires_customer_email || delivery_mode == "add_mail" {
        "email_only"
    } else {
        "none"
    };
    let row = sqlx::query_as::<_, PartnerProduct>(
        "INSERT INTO partner_products (
            provider_code, external_id, external_key, name, description, product_type, emoji, image_url,
            category_id, category_name, category_emoji, category_sort, product_position,
            delivery_mode, is_upgrade_account, requires_customer_email,
            partner_price_vnd, sell_price_vnd, stock, form_mode, last_synced_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, NOW())
         ON CONFLICT (provider_code, external_key) DO UPDATE SET
            external_id = EXCLUDED.external_id,
            name = EXCLUDED.name,
            description = EXCLUDED.description,
            product_type = EXCLUDED.product_type,
            emoji = EXCLUDED.emoji,
            image_url = EXCLUDED.image_url,
            category_id = EXCLUDED.category_id,
            category_name = EXCLUDED.category_name,
            category_emoji = EXCLUDED.category_emoji,
            category_sort = EXCLUDED.category_sort,
            product_position = EXCLUDED.product_position,
            delivery_mode = EXCLUDED.delivery_mode,
            is_upgrade_account = EXCLUDED.is_upgrade_account,
            requires_customer_email = (partner_products.form_mode = 'email_only'),
            partner_price_vnd = EXCLUDED.partner_price_vnd,
            sell_price_vnd = EXCLUDED.partner_price_vnd + COALESCE(partner_products.custom_markup_vnd, $21),
            stock = EXCLUDED.stock,
            last_synced_at = NOW(),
            updated_at = NOW()
         RETURNING *",
    )
    .bind(provider_code)
    .bind(external_id)
    .bind(external_key.trim())
    .bind(name.trim())
    .bind(description.trim())
    .bind(product_type.trim())
    .bind(emoji.trim())
    .bind(image_url)
    .bind(category_id)
    .bind(category_name)
    .bind(category_emoji)
    .bind(category_sort)
    .bind(product_position)
    .bind(delivery_mode.trim())
    .bind(is_upgrade_account)
    .bind(requires_customer_email)
    .bind(partner_price_vnd)
    .bind(sell_price_default)
    .bind(stock.max(0))
    .bind(initial_form_mode)
    .bind(default_markup_vnd)
    .fetch_one(pool)
    .await?;

    Ok(row)
}

/// Admin updates custom profit markup, visibility, maintenance status, purchase form & delivery format of a synced partner product.
#[allow(clippy::too_many_arguments)]
pub async fn update_product_admin(
    pool: &PgPool,
    product_id: Uuid,
    default_markup_vnd: i64,
    set_custom_markup: bool,
    custom_markup_vnd: Option<i64>,
    is_active: Option<bool>,
    is_maintenance: Option<bool>,
    maintenance_note: Option<&str>,
    form_mode: Option<&str>,
    form_timing: Option<&str>,
    custom_field_label: Option<&str>,
    delivery_template: Option<&str>,
    delivery_info_note: Option<&str>,
    delivery_image_url: Option<&str>,
) -> Result<PartnerProduct, AppError> {
    if let Some(m) = custom_markup_vnd {
        if m < 0 {
            return Err(AppError::Validation(
                "Giá lời riêng của sản phẩm không được âm.".to_string(),
            ));
        }
    }
    if let Some(fm) = form_mode {
        if !matches!(fm, "none" | "email_only" | "mail_pass_2fa" | "custom_note") {
            return Err(AppError::Validation(
                "Chế độ form không hợp lệ (chỉ chấp nhận none, email_only, mail_pass_2fa, custom_note).".to_string(),
            ));
        }
    }
    if let Some(ft) = form_timing {
        if !matches!(ft, "before_buy" | "after_buy") {
            return Err(AppError::Validation(
                "Thời điểm nhập form chỉ hỗ trợ: before_buy hoặc after_buy.".to_string(),
            ));
        }
    }

    let updated = sqlx::query_as::<_, PartnerProduct>(
        "UPDATE partner_products
         SET custom_markup_vnd = CASE WHEN $1 THEN $2 ELSE custom_markup_vnd END,
             sell_price_vnd = partner_price_vnd + COALESCE(
                 CASE WHEN $1 THEN $2 ELSE custom_markup_vnd END,
                 $3
             ),
             is_active = COALESCE($4, is_active),
             is_maintenance = COALESCE($5, is_maintenance),
             maintenance_note = COALESCE($6, maintenance_note),
             form_mode = COALESCE($7, form_mode),
             form_timing = COALESCE($8, form_timing),
             custom_field_label = COALESCE($9, custom_field_label),
             delivery_template = COALESCE($10, delivery_template),
             delivery_info_note = COALESCE($11, delivery_info_note),
             delivery_image_url = COALESCE($12, delivery_image_url),
             requires_customer_email = (COALESCE($7, form_mode) = 'email_only'),
             updated_at = NOW()
         WHERE id = $13
         RETURNING *",
    )
    .bind(set_custom_markup)
    .bind(custom_markup_vnd)
    .bind(default_markup_vnd)
    .bind(is_active)
    .bind(is_maintenance)
    .bind(maintenance_note.map(str::trim))
    .bind(form_mode)
    .bind(form_timing)
    .bind(custom_field_label.map(str::trim))
    .bind(delivery_template.map(str::trim))
    .bind(delivery_info_note.map(str::trim))
    .bind(delivery_image_url.map(str::trim))
    .bind(product_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Không tìm thấy sản phẩm đối tác.".to_string()))?;

    Ok(updated)
}

/// Atomically lock & reserve stock on a partner product inside a purchase transaction.
pub async fn reserve_stock_tx(
    tx: &mut Transaction<'_, Postgres>,
    product_id: Uuid,
    quantity: i32,
) -> Result<PartnerProduct, AppError> {
    let prod = sqlx::query_as::<_, PartnerProduct>(
        "SELECT * FROM partner_products WHERE id = $1 FOR UPDATE",
    )
    .bind(product_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| AppError::NotFound("Sản phẩm không còn tồn tại.".to_string()))?;

    if !prod.is_active {
        return Err(AppError::NotFound("Sản phẩm hiện đang tạm ngừng bán.".to_string()));
    }
    if prod.is_maintenance {
        let note = if prod.maintenance_note.trim().is_empty() {
            "Vui lòng thử lại sau."
        } else {
            prod.maintenance_note.trim()
        };
        return Err(AppError::Maintenance(format!(
            "{} đang bảo trì. {}",
            prod.name, note
        )));
    }
    if prod.stock < quantity {
        return Err(AppError::OutOfStock);
    }

    let updated = sqlx::query_as::<_, PartnerProduct>(
        "UPDATE partner_products
         SET stock = stock - $1,
             updated_at = NOW()
         WHERE id = $2
         RETURNING *",
    )
    .bind(quantity)
    .bind(product_id)
    .fetch_one(&mut **tx)
    .await?;

    Ok(updated)
}

#[allow(clippy::too_many_arguments)]
pub async fn create_order_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_code: &str,
    user_id: Uuid,
    product: &PartnerProduct,
    quantity: i32,
    initial_status: &str,
    awaiting_customer_input: bool,
    customer_email: Option<&str>,
    customer_input_encrypted: Option<&[u8]>,
    customer_input_nonce: Option<&[u8]>,
) -> Result<PartnerOrder, AppError> {
    let total_partner_cost = product.partner_price_vnd.saturating_mul(i64::from(quantity));
    let total_sell_price = product.sell_price_vnd.saturating_mul(i64::from(quantity));
    let profit = total_sell_price.saturating_sub(total_partner_cost);

    let order = sqlx::query_as::<_, PartnerOrder>(
        "INSERT INTO partner_orders (
            order_code, user_id, partner_product_id, provider_code,
            external_product_id, external_product_key, customer_email,
            customer_input_encrypted, customer_input_nonce,
            product_name, quantity, unit_partner_price_vnd, unit_sell_price_vnd,
            total_partner_cost_vnd, total_sell_price_vnd, profit_vnd, status,
            awaiting_customer_input
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)
         RETURNING *",
    )
    .bind(order_code)
    .bind(user_id)
    .bind(product.id)
    .bind(&product.provider_code)
    .bind(product.external_id)
    .bind(&product.external_key)
    .bind(customer_email.map(str::trim).filter(|s| !s.is_empty()))
    .bind(customer_input_encrypted)
    .bind(customer_input_nonce)
    .bind(&product.name)
    .bind(quantity)
    .bind(product.partner_price_vnd)
    .bind(product.sell_price_vnd)
    .bind(total_partner_cost)
    .bind(total_sell_price)
    .bind(profit)
    .bind(initial_status)
    .bind(awaiting_customer_input)
    .fetch_one(&mut **tx)
    .await?;

    Ok(order)
}

pub async fn update_order_customer_input(
    pool: &PgPool,
    order_id: Uuid,
    user_id: Uuid,
    customer_email: Option<&str>,
    customer_input_encrypted: Option<&[u8]>,
    customer_input_nonce: Option<&[u8]>,
) -> Result<PartnerOrder, AppError> {
    let updated = sqlx::query_as::<_, PartnerOrder>(
        "UPDATE partner_orders
         SET customer_email = COALESCE($1, customer_email),
             customer_input_encrypted = COALESCE($2, customer_input_encrypted),
             customer_input_nonce = COALESCE($3, customer_input_nonce),
             awaiting_customer_input = FALSE,
             updated_at = NOW()
         WHERE id = $4 AND user_id = $5 AND status = 'PENDING' AND awaiting_customer_input = TRUE
         RETURNING *",
    )
    .bind(customer_email.map(str::trim).filter(|s| !s.is_empty()))
    .bind(customer_input_encrypted)
    .bind(customer_input_nonce)
    .bind(order_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| {
        AppError::Conflict(
            "Đơn hàng không còn ở trạng thái chờ gửi thông tin.".to_string(),
        )
    })?;

    Ok(updated)
}

pub async fn find_order_by_id(
    pool: &PgPool,
    order_id: Uuid,
) -> Result<Option<PartnerOrder>, AppError> {
    let row = sqlx::query_as::<_, PartnerOrder>("SELECT * FROM partner_orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

pub async fn mark_order_processing(
    pool: &PgPool,
    order_id: Uuid,
) -> Result<PartnerOrder, AppError> {
    let updated = sqlx::query_as::<_, PartnerOrder>(
        "UPDATE partner_orders
         SET status = 'PROCESSING',
             error_note = NULL,
             updated_at = NOW()
         WHERE id = $1 AND status IN ('PENDING', 'PROCESSING')
         RETURNING *",
    )
    .bind(order_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| {
        AppError::Conflict("Đơn hàng không ở trạng thái chờ để đẩy API.".to_string())
    })?;
    Ok(updated)
}

pub async fn mark_order_error_note(
    pool: &PgPool,
    order_id: Uuid,
    restore_status: &str,
    error_note: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE partner_orders
         SET status = $1,
             error_note = $2,
             updated_at = NOW()
         WHERE id = $3",
    )
    .bind(restore_status)
    .bind(error_note)
    .bind(order_id)
    .execute(pool)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn mark_order_completed(
    pool: &PgPool,
    order_id: Uuid,
    partner_product_id: Uuid,
    quantity: i32,
    items_encrypted: &[u8],
    nonce: &[u8],
    upstream_order_code: Option<&str>,
    delivery_image_url: Option<&str>,
) -> Result<PartnerOrder, AppError> {
    let mut tx = pool.begin().await?;
    let order = sqlx::query_as::<_, PartnerOrder>(
        "UPDATE partner_orders
         SET status = 'COMPLETED',
             items_encrypted = $1,
             nonce = $2,
             upstream_order_code = COALESCE($3, upstream_order_code),
             delivery_image_url = COALESCE($4, delivery_image_url),
             awaiting_customer_input = FALSE,
             error_note = NULL,
             updated_at = NOW()
         WHERE id = $5
         RETURNING *",
    )
    .bind(items_encrypted)
    .bind(nonce)
    .bind(upstream_order_code)
    .bind(delivery_image_url.map(str::trim))
    .bind(order_id)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE partner_products
         SET sold_count = sold_count + $1,
             updated_at = NOW()
         WHERE id = $2",
    )
    .bind(quantity)
    .bind(partner_product_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(order)
}

pub async fn mark_order_refunded_tx(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    partner_product_id: Uuid,
    quantity: i32,
    error_note: &str,
) -> Result<PartnerOrder, AppError> {
    let order = sqlx::query_as::<_, PartnerOrder>(
        "UPDATE partner_orders
         SET status = 'REFUNDED',
             error_note = $1,
             updated_at = NOW()
         WHERE id = $2 AND status IN ('PENDING', 'PROCESSING')
         RETURNING *",
    )
    .bind(error_note)
    .bind(order_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| {
        AppError::Conflict("Đơn hàng đã được hoàn tiền hoặc đã hoàn tất trước đó.".to_string())
    })?;

    sqlx::query(
        "UPDATE partner_products
         SET stock = stock + $1,
             updated_at = NOW()
         WHERE id = $2",
    )
    .bind(quantity)
    .bind(partner_product_id)
    .execute(&mut **tx)
    .await?;

    Ok(order)
}

pub async fn list_orders_by_user(
    pool: &PgPool,
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<PartnerOrder>, AppError> {
    let rows = sqlx::query_as::<_, PartnerOrder>(
        "SELECT * FROM partner_orders
         WHERE user_id = $1
         ORDER BY created_at DESC
         LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_orders_for_admin(
    pool: &PgPool,
    limit: i64,
    offset: i64,
) -> Result<(Vec<PartnerOrder>, i64), AppError> {
    let rows = sqlx::query_as::<_, PartnerOrder>(
        "SELECT * FROM partner_orders
         ORDER BY created_at DESC
         LIMIT $1 OFFSET $2",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    let total: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM partner_orders")
        .fetch_one(pool)
        .await?;

    Ok((rows, total.0))
}
