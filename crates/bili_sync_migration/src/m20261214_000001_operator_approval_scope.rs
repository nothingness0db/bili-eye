use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // The unique idempotency_key still guards retries. A later, independently
        // approved add/remove/add must not be blocked by the first operation.
        let db = manager.get_connection();
        db.execute_unprepared("DROP INDEX IF EXISTS idx_operator_favorite_change_idempotent")
            .await?;
        db.execute_unprepared(
            "UPDATE operator_task SET status='ready' WHERE status IN ('approved','waiting_for_approval')",
        )
        .await?;
        db.execute_unprepared(
            "UPDATE operator_approval SET status='superseded' WHERE status IN ('pending','approved')",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Never discard history to force a downgrade when legitimate repeats exist.
        manager.get_connection().execute_unprepared(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_operator_favorite_change_idempotent ON operator_favorite_change(folder_id,bvid,action)"
        ).await?;
        Ok(())
    }
}
