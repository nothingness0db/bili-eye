use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "operator_model_source")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub base_url: String,
    pub api_key_cipher: Option<String>,
    pub secret_suffix: Option<String>,
    pub status: String,
    pub status_detail: String,
    pub quota_summary: String,
    pub last_checked_at: Option<DateTime>,
    pub enabled: bool,
    pub imported_from_eta: bool,
    pub device_session_json: Option<Json>,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
