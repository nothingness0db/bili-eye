use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "operator_candidate")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub task_id: i64,
    pub run_id: Option<i64>,
    pub aid: Option<i64>,
    pub bvid: String,
    pub title: String,
    pub upper_id: i64,
    pub upper_name: String,
    pub action: String,
    pub selected: bool,
    pub score: f64,
    pub reason: String,
    pub evidence_json: Json,
    pub source_url: String,
    pub created_at: DateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
