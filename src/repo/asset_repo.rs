use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Clone, FromRow)]
pub struct MediaAsset {
    pub id: Uuid,
    pub mime_type: String,
    pub file_name: String,
    pub data: Vec<u8>,
}

pub async fn create_asset(
    pool: &PgPool,
    mime_type: &str,
    file_name: &str,
    data: &[u8],
) -> Result<Uuid, AppError> {
    let row: (Uuid,) = sqlx::query_as(
        "INSERT INTO media_assets (mime_type, file_name, data)
         VALUES ($1, $2, $3)
         RETURNING id",
    )
    .bind(mime_type.trim())
    .bind(file_name.trim())
    .bind(data)
    .fetch_one(pool)
    .await?;

    Ok(row.0)
}

pub async fn find_asset_by_id(pool: &PgPool, id: Uuid) -> Result<Option<MediaAsset>, AppError> {
    let row = sqlx::query_as::<_, MediaAsset>(
        "SELECT id, mime_type, file_name, data FROM media_assets WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;

    Ok(row)
}
