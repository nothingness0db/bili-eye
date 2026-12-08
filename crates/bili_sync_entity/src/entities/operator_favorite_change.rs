use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "operator_favorite_change")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub task_id: i64,
    pub run_id: Option<i64>,
    pub folder_id: i64,
    pub bvid: String,
    pub action: String,
    pub status: String,
    pub before_json: Option<Json>,
    pub after_json: Option<Json>,
    #[sea_orm(unique)]
    pub idempotency_key: String,
    pub error: Option<String>,
    pub created_at: DateTime,
    pub executed_at: Option<DateTime>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
