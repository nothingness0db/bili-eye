use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "operator_task")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub conversation_id: Option<i64>,
    pub title: String,
    pub mode: String,
    pub status: String,
    pub goal: String,
    pub context_json: Json,
    pub rules_json: Json,
    pub plan_json: Option<Json>,
    pub folder_id: Option<i64>,
    pub folder_name: Option<String>,
    pub model_source_id: Option<i64>,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub created_at: DateTime,
    pub updated_at: DateTime,
    pub last_run_at: Option<DateTime>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
