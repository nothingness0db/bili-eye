use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in [
            SourceTable::Favorite,
            SourceTable::Collection,
            SourceTable::Submission,
            SourceTable::WatchLater,
        ] {
            manager
                .alter_table(
                    Table::alter()
                        .table(table)
                        .add_column(ColumnDef::new(Source::SaveOptions).json().null())
                        .to_owned(),
                )
                .await?;
        }

        // 数据快照使用视频状态的第六个子任务。旧记录需要清除完成位并重置该子任务，
        // 只补下历史缺失的快照，不重跑既有视频、NFO、UP 主与分页产物。
        let db = manager.get_connection();
        db.execute_unprepared("UPDATE video SET download_status = download_status & ~((1 << 31) | (7 << 15))")
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in [
            SourceTable::Favorite,
            SourceTable::Collection,
            SourceTable::Submission,
            SourceTable::WatchLater,
        ] {
            manager
                .alter_table(Table::alter().table(table).drop_column(Source::SaveOptions).to_owned())
                .await?;
        }
        Ok(())
    }
}

#[derive(DeriveIden, Clone, Copy)]
enum SourceTable {
    #[sea_orm(iden = "favorite")]
    Favorite,
    #[sea_orm(iden = "collection")]
    Collection,
    #[sea_orm(iden = "submission")]
    Submission,
    #[sea_orm(iden = "watch_later")]
    WatchLater,
}

#[derive(DeriveIden)]
enum Source {
    SaveOptions,
}
