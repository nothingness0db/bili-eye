use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use futures::StreamExt;
use regex::Regex;
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::AsyncWriteExt;

use crate::bilibili::{BiliClient, BiliError, BiliOperation, Credential, MAX_FAVORITE_WRITE_BATCH, Validate};
use crate::config::CONFIG_DIR;

const SEARCH_URL: &str = "https://api.bilibili.com/x/web-interface/search/type";
const VIDEO_DETAIL_URL: &str = "https://api.bilibili.com/x/web-interface/view";
const PLAY_URL: &str = "https://api.bilibili.com/x/player/playurl";
const FAVORITE_FOLDERS_URL: &str = "https://api.bilibili.com/x/v3/fav/folder/created/list-all";
const FAVORITE_CREATE_URL: &str = "https://api.bilibili.com/x/v3/fav/folder/add";
const FAVORITE_RESOURCE_LIST_URL: &str = "https://api.bilibili.com/x/v3/fav/resource/list";
const FAVORITE_BATCH_DEAL_URL: &str = "https://api.bilibili.com/x/v3/fav/resource/batch-deal";
const MAX_FRAME_VIDEO_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SearchUser {
    pub mid: i64,
    pub uname: String,
    pub face: String,
    pub sign: String,
    pub fans: i64,
    pub videos: i64,
    pub official: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SearchVideo {
    pub bvid: String,
    pub title: String,
    pub author: String,
    pub mid: i64,
    pub description: String,
    pub cover: String,
    pub duration: String,
    pub play: i64,
    pub pubdate: i64,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage<T> {
    pub page: u64,
    pub page_size: u64,
    pub total: u64,
    pub items: Vec<T>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OperatorVideoDetail {
    pub aid: i64,
    pub bvid: String,
    pub cid: i64,
    pub title: String,
    pub description: String,
    pub cover: String,
    pub owner_mid: i64,
    pub owner_name: String,
    pub pubdate: i64,
    pub duration: u64,
    pub pages: Vec<OperatorPage>,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OperatorPage {
    pub cid: i64,
    pub page: i32,
    pub name: String,
    pub duration: u32,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteFolder {
    pub id: i64,
    pub name: String,
    pub media_count: i64,
    pub privacy: i64,
    pub cover: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteResource {
    pub aid: i64,
    pub bvid: String,
    pub title: String,
    pub cover: String,
    pub upper_id: i64,
    pub upper_name: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum FavoriteWriteAction {
    Add,
    Remove,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteWriteOutcome {
    pub action: FavoriteWriteAction,
    pub folder_id: i64,
    pub aids: Vec<i64>,
}

impl BiliClient {
    pub async fn operator_search_users(
        &self,
        credential: &Credential,
        keyword: &str,
        page: u64,
        page_size: u64,
    ) -> Result<SearchPage<SearchUser>> {
        let request = self
            .request_for(BiliOperation::Search, Method::GET, SEARCH_URL, credential)
            .await?
            .query(&[("search_type", "bili_user"), ("keyword", keyword)])
            .query(&[("page", page.to_string()), ("page_size", page_size.to_string())]);
        let value = self.send_operator_json(request).await?;
        let data = &value["data"];
        let items: Vec<SearchUser> = data["result"]
            .as_array()
            .map(|items| items.iter().map(parse_search_user).collect())
            .transpose()?
            .unwrap_or_default();
        Ok(SearchPage {
            page: data["page"].as_u64().unwrap_or(page),
            page_size: data["pagesize"].as_u64().unwrap_or(page_size),
            total: data["numResults"].as_u64().unwrap_or(items.len() as u64),
            items,
        })
    }

    pub async fn operator_search_videos(
        &self,
        credential: &Credential,
        keyword: &str,
        page: u64,
        page_size: u64,
    ) -> Result<SearchPage<SearchVideo>> {
        let request = self
            .request_for(BiliOperation::Search, Method::GET, SEARCH_URL, credential)
            .await?
            .query(&[("search_type", "video"), ("keyword", keyword)])
            .query(&[("page", page.to_string()), ("page_size", page_size.to_string())]);
        let value = self.send_operator_json(request).await?;
        let data = &value["data"];
        let items: Vec<SearchVideo> = data["result"]
            .as_array()
            .map(|items| items.iter().map(parse_search_video).collect())
            .transpose()?
            .unwrap_or_default();
        Ok(SearchPage {
            page: data["page"].as_u64().unwrap_or(page),
            page_size: data["pagesize"].as_u64().unwrap_or(page_size),
            total: data["numResults"].as_u64().unwrap_or(items.len() as u64),
            items,
        })
    }

    pub async fn operator_video_detail(&self, credential: &Credential, bvid: &str) -> Result<OperatorVideoDetail> {
        let request = self
            .request_for(BiliOperation::Detail, Method::GET, VIDEO_DETAIL_URL, credential)
            .await?
            .query(&[("bvid", bvid)]);
        let value = self.send_operator_json(request).await?;
        parse_video_detail(&value["data"])
    }

    pub async fn operator_sample_frames(
        &self,
        credential: &Credential,
        video: &OperatorVideoDetail,
        evidence_key: &str,
    ) -> Result<Vec<String>> {
        let request = self
            .request_for(BiliOperation::Frame, Method::GET, PLAY_URL, credential)
            .await?
            .query(&[
                ("bvid", video.bvid.clone()),
                ("cid", video.cid.to_string()),
                ("qn", "16".to_string()),
                ("fnval", "16".to_string()),
                ("fourk", "0".to_string()),
            ]);
        let value = self.send_operator_json(request).await?;
        let stream_url = select_low_bitrate_stream(&value["data"])?;
        let response = self
            .client
            .request(Method::GET, stream_url, Some(credential))
            .send()
            .await
            .context("下载低码率视频流失败")?;
        let status = response.status();
        if status == StatusCode::FORBIDDEN || status == StatusCode::PRECONDITION_FAILED {
            let error = anyhow::Error::new(BiliError::InvalidStatusCode(
                status.as_u16(),
                status.canonical_reason().unwrap_or("Unknown"),
            ));
            self.note_risk_error(&error);
            return Err(error);
        }
        let response = response.error_for_status().context("下载低码率视频流失败")?;

        let safe_key = safe_path_segment(evidence_key).context("frame evidence key is invalid")?;
        let output_dir = CONFIG_DIR.join("operator").join("frames").join(safe_key);
        tokio::fs::create_dir_all(&output_dir).await?;
        let input_path = output_dir.join("source.mp4");
        write_limited_stream(response, &input_path, MAX_FRAME_VIDEO_BYTES).await?;

        let mut frames = Vec::new();
        for (index, ratio) in [0.12_f64, 0.38, 0.68].into_iter().enumerate() {
            let output = output_dir.join(format!("frame-{:02}.jpg", index + 1));
            let timestamp = (video.duration.max(3) as f64 * ratio).max(1.0);
            let status = tokio::process::Command::new("ffmpeg")
                .arg("-hide_banner")
                .arg("-loglevel")
                .arg("error")
                .arg("-y")
                .arg("-ss")
                .arg(format!("{timestamp:.2}"))
                .arg("-i")
                .arg(&input_path)
                .arg("-frames:v")
                .arg("1")
                .arg("-vf")
                .arg("scale=-2:360")
                .arg("-q:v")
                .arg("4")
                .arg(&output)
                .status()
                .await
                .context("执行本机 ffmpeg 抽帧失败")?;
            if status.success() {
                frames.push(format!("/api/operator/frames/{safe_key}/frame-{:02}.jpg", index + 1));
            }
        }
        let _ = tokio::fs::remove_file(input_path).await;
        ensure!(!frames.is_empty(), "未能从低码率视频流提取帧");
        Ok(frames)
    }

    pub async fn operator_favorite_folders(&self, credential: &Credential, up_mid: i64) -> Result<Vec<FavoriteFolder>> {
        let request = self
            .request_for(
                BiliOperation::FavoriteRead,
                Method::GET,
                FAVORITE_FOLDERS_URL,
                credential,
            )
            .await?
            .query(&[("up_mid", up_mid.to_string())]);
        let value = self.send_operator_json(request).await?;
        let list = value["data"]["list"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        list.iter()
            .map(|item| {
                Ok(FavoriteFolder {
                    id: required_i64(item, "id")?,
                    name: optional_string(item, "title"),
                    media_count: item["media_count"].as_i64().unwrap_or(0),
                    privacy: item["attr"].as_i64().unwrap_or(0),
                    cover: optional_string(item, "cover"),
                })
            })
            .collect()
    }

    pub async fn operator_create_favorite_folder(
        &self,
        credential: &Credential,
        name: &str,
        privacy: i64,
    ) -> Result<FavoriteFolder> {
        let request = self
            .request_for(
                BiliOperation::FavoriteWrite,
                Method::POST,
                FAVORITE_CREATE_URL,
                credential,
            )
            .await?
            .form(&[
                ("title", name.to_string()),
                ("privacy", if privacy == 0 { "0" } else { "1" }.to_string()),
                ("csrf", credential.bili_jct.clone()),
            ]);
        let value = self.send_operator_json(request).await?;
        let data = &value["data"];
        Ok(FavoriteFolder {
            id: required_i64(data, "id")?,
            name: data["title"].as_str().unwrap_or(name).to_string(),
            media_count: 0,
            privacy,
            cover: String::new(),
        })
    }

    pub async fn operator_favorite_resources(
        &self,
        credential: &Credential,
        folder_id: i64,
        page: u64,
        page_size: u64,
    ) -> Result<Vec<FavoriteResource>> {
        let request = self
            .request_for(
                BiliOperation::FavoriteRead,
                Method::GET,
                FAVORITE_RESOURCE_LIST_URL,
                credential,
            )
            .await?
            .query(&[
                ("media_id", folder_id.to_string()),
                ("pn", page.to_string()),
                ("ps", page_size.to_string()),
                ("platform", "web".to_string()),
            ]);
        let value = self.send_operator_json(request).await?;
        value["data"]["medias"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        Ok(FavoriteResource {
                            aid: required_i64(item, "id")?,
                            bvid: optional_string(item, "bvid"),
                            title: optional_string(item, "title"),
                            cover: optional_string(item, "cover"),
                            upper_id: item["upper"]["mid"].as_i64().unwrap_or(0),
                            upper_name: optional_string(&item["upper"], "name"),
                        })
                    })
                    .collect()
            })
            .transpose()
            .map(Option::unwrap_or_default)
    }

    pub async fn operator_write_favorites(
        &self,
        credential: &Credential,
        action: FavoriteWriteAction,
        folder_id: i64,
        aids: &[i64],
    ) -> Result<FavoriteWriteOutcome> {
        ensure!(!aids.is_empty(), "收藏写批次不能为空");
        ensure!(
            aids.len() <= MAX_FAVORITE_WRITE_BATCH,
            "单次收藏写最多 {MAX_FAVORITE_WRITE_BATCH} 条"
        );
        let resources = aids.iter().map(|aid| format!("{aid}:2")).collect::<Vec<_>>().join(",");
        let mut form = vec![
            ("resources", resources),
            ("platform", "web".to_string()),
            ("csrf", credential.bili_jct.clone()),
        ];
        match action {
            FavoriteWriteAction::Add => form.push(("add_media_ids", folder_id.to_string())),
            FavoriteWriteAction::Remove => form.push(("del_media_ids", folder_id.to_string())),
        }
        let request = self
            .request_for(
                BiliOperation::FavoriteWrite,
                Method::POST,
                FAVORITE_BATCH_DEAL_URL,
                credential,
            )
            .await?
            .form(&form);
        self.send_operator_json(request).await?;
        Ok(FavoriteWriteOutcome {
            action,
            folder_id,
            aids: aids.to_vec(),
        })
    }

    async fn send_operator_json(&self, request: reqwest::RequestBuilder) -> Result<Value> {
        let response = request.send().await.context("请求 B 站失败")?;
        let status = response.status();
        if status == StatusCode::FORBIDDEN || status == StatusCode::PRECONDITION_FAILED {
            let error = anyhow::Error::new(BiliError::InvalidStatusCode(
                status.as_u16(),
                status.canonical_reason().unwrap_or("Unknown"),
            ));
            self.note_risk_error(&error);
            return Err(error);
        }
        let response = response.error_for_status().context("B 站 HTTP 请求失败")?;
        let value = response.json::<Value>().await.context("解析 B 站 JSON 失败")?;
        match value.clone().validate() {
            Ok(value) => Ok(value),
            Err(error) => {
                self.note_risk_error(&error);
                Err(error)
            }
        }
    }
}

pub fn frame_path(evidence_key: &str, filename: &str) -> Option<PathBuf> {
    let safe_key = safe_path_segment(evidence_key)?;
    if filename.contains("..")
        || !filename
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return None;
    }
    Some(CONFIG_DIR.join("operator").join("frames").join(safe_key).join(filename))
}

fn safe_path_segment(value: &str) -> Option<&str> {
    let valid =
        !value.is_empty() && value.len() <= 80 && value.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-');
    valid.then_some(value)
}

async fn write_limited_stream(response: reqwest::Response, path: &Path, max_bytes: usize) -> Result<()> {
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes as u64)
    {
        bail!("低码率视频流超过 {max_bytes} 字节上限");
    }
    let mut stream = response.bytes_stream();
    let mut file = tokio::fs::File::create(path).await?;
    let mut written = 0usize;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        written = written.saturating_add(chunk.len());
        ensure!(written <= max_bytes, "低码率视频流超过 {max_bytes} 字节上限");
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    Ok(())
}

fn parse_search_user(value: &Value) -> Result<SearchUser> {
    Ok(SearchUser {
        mid: required_i64(value, "mid")?,
        uname: strip_tags(&optional_string(value, "uname")),
        face: normalize_url(&optional_string(value, "upic")),
        sign: optional_string(value, "usign"),
        fans: value["fans"].as_i64().unwrap_or(0),
        videos: value["videos"].as_i64().unwrap_or(0),
        official: value["official_verify"]["desc"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    })
}

fn parse_search_video(value: &Value) -> Result<SearchVideo> {
    Ok(SearchVideo {
        bvid: optional_string(value, "bvid"),
        title: strip_tags(&optional_string(value, "title")),
        author: strip_tags(&optional_string(value, "author")),
        mid: required_i64(value, "mid")?,
        description: strip_tags(&optional_string(value, "description")),
        cover: normalize_url(&optional_string(value, "pic")),
        duration: optional_string(value, "duration"),
        play: value["play"].as_i64().unwrap_or(0),
        pubdate: value["pubdate"].as_i64().unwrap_or(0),
        tags: optional_string(value, "tag")
            .split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
    })
}

fn parse_video_detail(value: &Value) -> Result<OperatorVideoDetail> {
    let pages = value["pages"]
        .as_array()
        .map(|pages| {
            pages
                .iter()
                .enumerate()
                .map(|(index, page)| OperatorPage {
                    cid: page["cid"].as_i64().unwrap_or_default(),
                    page: page["page"].as_i64().unwrap_or(index as i64 + 1) as i32,
                    name: optional_string(page, "part"),
                    duration: page["duration"].as_u64().unwrap_or(0) as u32,
                    width: page["dimension"]["width"].as_u64().map(|value| value as u32),
                    height: page["dimension"]["height"].as_u64().map(|value| value as u32),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let cid = value["cid"]
        .as_i64()
        .or_else(|| pages.first().map(|page| page.cid))
        .context("视频详情缺少 cid")?;
    Ok(OperatorVideoDetail {
        aid: required_i64(value, "aid")?,
        bvid: optional_string(value, "bvid"),
        cid,
        title: optional_string(value, "title"),
        description: optional_string(value, "desc"),
        cover: normalize_url(&optional_string(value, "pic")),
        owner_mid: required_i64(&value["owner"], "mid")?,
        owner_name: optional_string(&value["owner"], "name"),
        pubdate: value["pubdate"].as_i64().unwrap_or(0),
        duration: value["duration"].as_u64().unwrap_or(0),
        pages,
        tags: value["tag"]
            .as_array()
            .map(|tags| {
                tags.iter()
                    .filter_map(|tag| tag["tag_name"].as_str().map(ToOwned::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

fn select_low_bitrate_stream(data: &Value) -> Result<&str> {
    if let Some(videos) = data["dash"]["video"].as_array() {
        let url = videos
            .iter()
            .filter_map(|video| {
                video["baseUrl"]
                    .as_str()
                    .or_else(|| video["base_url"].as_str())
                    .map(|url| (video["bandwidth"].as_u64().unwrap_or(u64::MAX), url))
            })
            .min_by_key(|(bandwidth, _)| *bandwidth)
            .map(|(_, url)| url);
        if let Some(url) = url {
            return Ok(url);
        }
    }
    data["durl"]
        .as_array()
        .and_then(|urls| urls.first())
        .and_then(|entry| entry["url"].as_str())
        .context("播放地址中没有可用视频流")
}

fn required_i64(value: &Value, key: &str) -> Result<i64> {
    value[key]
        .as_i64()
        .or_else(|| value[key].as_str().and_then(|value| value.parse().ok()))
        .with_context(|| format!("B 站响应缺少字段 {key}"))
}

fn optional_string(value: &Value, key: &str) -> String {
    match &value[key] {
        Value::String(value) => value.clone(),
        Value::Number(value) => value.to_string(),
        _ => String::new(),
    }
}

fn strip_tags(value: &str) -> String {
    static TAG: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    TAG.get_or_init(|| Regex::new(r"<[^>]+>").expect("valid html tag regex"))
        .replace_all(value, "")
        .to_string()
}

fn normalize_url(value: &str) -> String {
    if value.starts_with("//") {
        format!("https:{value}")
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_search_fixtures_without_hitting_bilibili() {
        let user = serde_json::json!({
            "mid": 42,
            "uname": "<em class=\"keyword\">测试</em>UP",
            "upic": "//i0.hdslb.com/avatar.jpg",
            "usign": "本地夹具",
            "fans": 123,
            "videos": 4,
            "official_verify": {"desc": "认证"}
        });
        let parsed = parse_search_user(&user).unwrap();
        assert_eq!(parsed.uname, "测试UP");
        assert!(parsed.face.starts_with("https://"));

        let video = serde_json::json!({
            "bvid": "BVDEMO001",
            "title": "<em>低码率</em> 抽帧",
            "author": "测试 UP",
            "mid": 42,
            "description": "简介",
            "pic": "//i0.hdslb.com/cover.jpg",
            "duration": "01:20",
            "play": 999,
            "pubdate": 1,
            "tag": "测试,抽帧"
        });
        assert_eq!(parse_search_video(&video).unwrap().tags, ["测试", "抽帧"]);
    }

    #[test]
    fn selects_lowest_bandwidth_dash_stream() {
        let fixture = serde_json::json!({
            "dash": {
                "video": [
                    {"baseUrl": "https://example/high.m4s", "bandwidth": 9000},
                    {"baseUrl": "https://example/low.m4s", "bandwidth": 300}
                ]
            }
        });
        assert_eq!(select_low_bitrate_stream(&fixture).unwrap(), "https://example/low.m4s");
    }

    #[test]
    fn frame_paths_reject_traversal() {
        assert!(frame_path("../x", "frame-01.jpg").is_none());
        assert!(frame_path("run-1", "../secret").is_none());
        assert!(frame_path("run-1", "frame-01.jpg").is_some());
    }
}
