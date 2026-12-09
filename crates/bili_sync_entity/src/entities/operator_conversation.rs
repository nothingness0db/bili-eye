use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "operator_conversation")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub title: String,
    pub task_id: Option<i64>,
    pub status: String,
    pub summary: String,
    pub context_json: Json,
    pub model_source_id: Option<i64>,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub created_at: DateTime,
    pub updated_at: DateTime,
    pub last_message_at: DateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
