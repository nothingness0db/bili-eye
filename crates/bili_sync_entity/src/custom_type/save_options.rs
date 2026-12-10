use sea_orm::FromJsonQueryResult;
use serde::{Deserialize, Serialize};

/// 单个视频源要保存的内容。旧数据没有该字段时由应用层按默认全开处理。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, FromJsonQueryResult)]
#[serde(default, rename_all = "camelCase")]
pub struct SaveOptions {
    pub video_file: bool,
    pub cover: bool,
    pub title: bool,
    pub description: bool,
    pub video_snapshot: bool,
    pub upper_avatar: bool,
    pub upper_info: bool,
    pub danmaku: bool,
    pub subtitle: bool,
}

impl SaveOptions {
    pub fn enabled_count(&self) -> usize {
        [
            self.video_file,
            self.cover,
            self.title,
            self.description,
            self.video_snapshot,
            self.upper_avatar,
            self.upper_info,
            self.danmaku,
            self.subtitle,
        ]
        .into_iter()
        .filter(|enabled| *enabled)
        .count()
    }

    pub fn nfo_enabled(&self) -> bool {
        self.title || self.description
    }
}

impl Default for SaveOptions {
    fn default() -> Self {
        Self {
            video_file: true,
            cover: true,
            title: true,
            description: true,
            video_snapshot: true,
            upper_avatar: true,
            upper_info: true,
            danmaku: true,
            subtitle: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_json_and_missing_fields_default_to_enabled() {
        let options: SaveOptions = serde_json::from_str(r#"{"title":false}"#).unwrap();
        assert!(!options.title);
        assert!(options.description);
        assert_eq!(
            serde_json::to_value(SaveOptions::default()).unwrap()["videoSnapshot"],
            true
        );
    }
}
