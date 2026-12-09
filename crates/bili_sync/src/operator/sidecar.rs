use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::operator::analytics::TOOL_CATALOG;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SidecarStatus {
    pub available: bool,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub source: Option<String>,
    pub reason: Option<String>,
    pub chat_ops_exposed_by_agentd: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperatorPlan {
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub goal: String,
    #[serde(default = "default_action")]
    pub favorite_action: String,
    #[serde(default)]
    pub search_terms: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub exclusions: Vec<String>,
    pub folder_id: Option<i64>,
    pub folder_name: Option<String>,
    #[serde(default)]
    pub questions: Vec<String>,
    #[serde(default)]
    pub tool_requests: Vec<ToolRequest>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRequest {
    pub tool: String,
    #[serde(default)]
    pub arguments: Value,
}

#[derive(Clone, Debug)]
pub struct DecisionResponse {
    pub plan: OperatorPlan,
    pub raw: Value,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
}

#[derive(Clone)]
pub struct OperatorSidecar {
    provider: String,
    model: String,
    endpoint: String,
    api_key: String,
    headers: BTreeMap<String, String>,
    source: String,
    demo: bool,
    client: reqwest::Client,
}

impl OperatorSidecar {
    pub fn from_model_source(
        source: &bili_sync_entity::operator_model_source::Model,
        model: &bili_sync_entity::operator_model::Model,
        api_key: String,
    ) -> Result<Self> {
        ensure!(source.enabled, "模型服务已停用");
        ensure!(
            matches!(source.status.as_str(), "ready" | "rate_limited"),
            "模型服务当前不可用：{}",
            source.status_detail
        );
        ensure!(model.enabled, "模型已停用");
        let (endpoint, api_key, source_label) = if source.kind == "eta_gateway" {
            let adapter_url = std::env::var("BILI_EYE_OPERATOR_ETA_ADAPTER_URL").context(
                "Eta Token Plan 生成需要本机 Eta adapter：设置 BILI_EYE_OPERATOR_ETA_ADAPTER_URL；\
                 该 adapter 必须通过 token 保护的 model.stream/会话层调用 Eta，不得暴露 CPA /v1 key",
            )?;
            (
                chat_completions_url(&adapter_url)?,
                std::env::var("BILI_EYE_OPERATOR_ETA_ADAPTER_TOKEN").unwrap_or_default(),
                "eta_gateway_adapter".to_string(),
            )
        } else {
            (
                chat_completions_url(&source.base_url)?,
                api_key,
                format!("model_service:{}", source.id),
            )
        };
        Ok(Self {
            provider: source.name.clone(),
            model: model.model_id.clone(),
            endpoint,
            api_key,
            headers: BTreeMap::new(),
            source: source_label,
            demo: false,
            client: build_client()?,
        })
    }

    pub fn discover() -> Result<Option<Self>> {
        if std::env::var("BILI_EYE_OPERATOR_DEMO").as_deref() == Ok("1") {
            return Ok(Some(Self {
                provider: "eta-fixture".to_string(),
                model: "deterministic-demo".to_string(),
                endpoint: String::new(),
                api_key: String::new(),
                headers: BTreeMap::new(),
                source: "offline_fixture".to_string(),
                demo: true,
                client: build_client()?,
            }));
        }

        if let Ok(endpoint) = std::env::var("BILI_EYE_OPERATOR_SIDECAR_URL") {
            let api_key = std::env::var("BILI_EYE_OPERATOR_API_KEY").unwrap_or_default();
            let model = std::env::var("BILI_EYE_OPERATOR_MODEL").unwrap_or_else(|_| "agent-default".to_string());
            ensure_secure_endpoint(&endpoint)?;
            return Ok(Some(Self {
                provider: std::env::var("BILI_EYE_OPERATOR_PROVIDER").unwrap_or_else(|_| "custom".to_string()),
                model,
                endpoint,
                api_key: api_key.to_string(),
                headers: BTreeMap::new(),
                source: "environment".to_string(),
                demo: false,
                client: build_client()?,
            }));
        }

        let config_path = eta_config_path();
        if !config_path.is_file() {
            return Ok(None);
        }
        let value: Value = serde_json::from_str(
            &std::fs::read_to_string(&config_path)
                .with_context(|| format!("读取 Eta 配置失败：{}", config_path.display()))?,
        )
        .context("解析 Eta 配置失败")?;
        let preferred_provider = std::env::var("BILI_EYE_OPERATOR_PROVIDER").ok();
        let preferred_model = std::env::var("BILI_EYE_OPERATOR_MODEL").ok();
        let Some(providers) = value["providers"].as_array() else {
            return Ok(None);
        };
        for provider in providers {
            let provider_id = provider["id"].as_str().unwrap_or_default();
            if preferred_provider
                .as_deref()
                .is_some_and(|preferred| preferred != provider_id)
            {
                continue;
            }
            let Some(base_url) = provider["baseUrl"].as_str() else {
                continue;
            };
            let api_key = provider["apiKey"].as_str().unwrap_or_default();
            if api_key.is_empty() {
                continue;
            }
            let Some(model) = choose_model(provider, preferred_model.as_deref()) else {
                continue;
            };
            let endpoint = chat_completions_url(base_url)?;
            let headers = provider["headers"]
                .as_object()
                .map(|headers| {
                    headers
                        .iter()
                        .filter_map(|(key, value)| value.as_str().map(|value| (key.clone(), value.to_string())))
                        .collect()
                })
                .unwrap_or_default();
            return Ok(Some(Self {
                provider: provider["name"]
                    .as_str()
                    .filter(|name| !name.is_empty())
                    .unwrap_or(provider_id)
                    .to_string(),
                model,
                endpoint,
                api_key: api_key.to_string(),
                headers,
                source: "eta_provider_config".to_string(),
                demo: false,
                client: build_client()?,
            }));
        }
        Ok(None)
    }

    pub fn status(&self) -> SidecarStatus {
        SidecarStatus {
            available: true,
            provider: Some(self.provider.clone()),
            model: Some(self.model.clone()),
            source: Some(self.source.clone()),
            reason: None,
            // Eta 0.5.1-rc.3 exposes provider/session ops but no llm chat RPC.
            chat_ops_exposed_by_agentd: false,
        }
    }

    pub fn public_status() -> SidecarStatus {
        match Self::discover() {
            Ok(Some(sidecar)) => sidecar.status(),
            Ok(None) => SidecarStatus {
                available: false,
                provider: None,
                model: None,
                source: None,
                reason: Some("未找到可用的 Eta provider 或 Operator sidecar；快捷操作不可用".to_string()),
                chat_ops_exposed_by_agentd: false,
            },
            Err(error) => SidecarStatus {
                available: false,
                provider: None,
                model: None,
                source: None,
                reason: Some(format!("Operator sidecar 配置无效：{error:#}")),
                chat_ops_exposed_by_agentd: false,
            },
        }
    }

    pub async fn decide(
        &self,
        messages: &[SidecarMessage],
        task_rules: &Value,
        tool_results: &[Value],
    ) -> Result<DecisionResponse> {
        if self.demo {
            return demo_decision(messages, task_rules, tool_results);
        }
        let system = system_prompt();
        let mut request_messages = vec![json!({"role": "system", "content": system})];
        request_messages.extend(messages.iter().map(|message| {
            json!({
                "role": message.role,
                "content": message.content
            })
        }));
        request_messages.push(json!({
            "role": "user",
            "content": format!(
                "当前任务持久化规则：{task_rules}\n可用本地工具结果：{}",
                serde_json::to_string(tool_results)?
            )
        }));
        let mut request = self
            .client
            .post(&self.endpoint)
            .timeout(Duration::from_secs(60))
            .json(&json!({
                "model": self.model,
                "messages": request_messages,
                "temperature": 0.1,
                "response_format": {"type": "json_object"}
            }));
        if !self.api_key.is_empty() {
            request = request.bearer_auth(&self.api_key);
        }
        for (key, value) in &self.headers {
            request = request.header(key, value);
        }
        let response = request.send().await.context("请求 Operator sidecar 失败")?;
        let status = response.status();
        let body = response.text().await.context("读取 Operator sidecar 响应失败")?;
        ensure!(
            status.is_success(),
            "Operator sidecar 返回 HTTP {}：{}",
            status.as_u16(),
            truncate(&body, 300)
        );
        let value: Value = serde_json::from_str(&body).context("Operator sidecar 响应不是 JSON")?;
        let content = value["choices"][0]["message"]["content"]
            .as_str()
            .context("Operator sidecar 响应缺少 choices[0].message.content")?;
        let plan: OperatorPlan =
            serde_json::from_str(strip_json_fence(content)).context("Operator sidecar 未返回合法结构化计划")?;
        validate_plan(&plan)?;
        Ok(DecisionResponse {
            plan,
            raw: value["choices"][0]["message"].clone(),
            prompt_tokens: value["usage"]["prompt_tokens"].as_i64().unwrap_or(0),
            completion_tokens: value["usage"]["completion_tokens"].as_i64().unwrap_or(0),
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SidecarMessage {
    pub role: String,
    pub content: String,
}

pub fn validate_plan(plan: &OperatorPlan) -> Result<()> {
    ensure!(
        matches!(
            plan.mode.as_str(),
            "favorite_maintenance" | "analysis" | "search" | "video_review"
        ),
        "不支持的 Operator 模式 {}",
        plan.mode
    );
    ensure!(
        matches!(plan.favorite_action.as_str(), "add" | "remove" | "none"),
        "不支持的收藏动作 {}",
        plan.favorite_action
    );
    ensure!(
        plan.tool_requests
            .iter()
            .all(|request| TOOL_CATALOG.iter().any(|(name, _)| *name == request.tool)),
        "Operator 请求了未授权的分析工具"
    );
    Ok(())
}

fn system_prompt() -> String {
    let tools = TOOL_CATALOG
        .iter()
        .map(|(name, description)| format!("- {name}: {description}"))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "你是 Bili Eye Operator 的计划器，只返回一个 JSON 对象。\n\
         安全边界：你没有 Cookie、CSRF、原始 HTTP、SQL、Shell 或文件系统权限；不得要求这些能力。\n\
         up 主 mid 只能作为上传者元数据或明确排除条件，不能作为视频内容相关性依据。\n\
         收藏写必须先预览并等待人工批准；只允许对用户明确指定的已有 folder_id 做逐视频 add/remove，禁止整夹删除。\n\
         信息不足时把问题写入 questions，不要猜测 folder_id。\n\
         JSON 字段：mode(favorite_maintenance|analysis|search|video_review), title, goal, \
         favoriteAction(add|remove|none), searchTerms[], keywords[], exclusions[], folderId|null, \
         folderName|null, questions[], toolRequests[{{tool, arguments}}]。\n\
         可用本地只读工具：\n{tools}"
    )
}

fn demo_decision(messages: &[SidecarMessage], rules: &Value, tool_results: &[Value]) -> Result<DecisionResponse> {
    let latest = messages
        .iter()
        .rev()
        .find(|message| message.role == "user")
        .map(|message| message.content.as_str())
        .unwrap_or_default();
    let remove = ["取消收藏", "移除收藏", "移出收藏夹", "清理收藏"]
        .iter()
        .any(|term| latest.contains(term));
    let add = ["加入收藏", "添加收藏", "收藏视频", "收进"]
        .iter()
        .any(|term| latest.contains(term));
    let analysis = ["分析", "报告", "趋势", "对比", "异常"]
        .iter()
        .any(|term| latest.contains(term));
    let mode = if remove || add {
        "favorite_maintenance"
    } else if analysis {
        "analysis"
    } else {
        "search"
    };
    let folder_id = rules["folderId"]
        .as_i64()
        .or_else(|| rules["selectedFolderId"].as_i64())
        .or_else(|| extract_first_number(latest));
    let queries = extract_keywords(latest);
    let mut exclusions = rules["exclusions"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(ToOwned::to_owned))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for exclusion in extract_exclusions(latest) {
        if !exclusions.contains(&exclusion) {
            exclusions.push(exclusion);
        }
    }
    let plan = OperatorPlan {
        mode: mode.to_string(),
        title: if remove {
            "收藏夹候选清理"
        } else if add {
            "候选视频收藏"
        } else if analysis {
            "订阅数据诊断"
        } else {
            "内容检索"
        }
        .to_string(),
        goal: latest.to_string(),
        favorite_action: if remove {
            "remove"
        } else if add {
            "add"
        } else {
            "none"
        }
        .to_string(),
        search_terms: queries.clone(),
        keywords: queries,
        exclusions,
        folder_id,
        folder_name: rules["folderName"]
            .as_str()
            .or_else(|| rules["selectedFolderName"].as_str())
            .map(ToOwned::to_owned),
        questions: if mode == "favorite_maintenance" && folder_id.is_none() {
            vec!["请选择要维护的已有收藏夹（folder_id）。".to_string()]
        } else {
            Vec::new()
        },
        tool_requests: if analysis && tool_results.is_empty() {
            vec![
                ToolRequest {
                    tool: "sources".to_string(),
                    arguments: json!({}),
                },
                ToolRequest {
                    tool: "upper_stats".to_string(),
                    arguments: json!({"compare": true}),
                },
                ToolRequest {
                    tool: "videos".to_string(),
                    arguments: json!({"anomaliesOnly": true}),
                },
            ]
        } else {
            Vec::new()
        },
    };
    Ok(DecisionResponse {
        plan,
        raw: json!({"provider": "offline_fixture"}),
        prompt_tokens: latest.chars().count() as i64,
        completion_tokens: 0,
    })
}

fn default_mode() -> String {
    "search".to_string()
}

fn default_action() -> String {
    "none".to_string()
}

fn extract_first_number(value: &str) -> Option<i64> {
    let digits = value
        .chars()
        .skip_while(|ch| !ch.is_ascii_digit())
        .take_while(|ch| ch.is_ascii_digit())
        .collect::<String>();
    digits.parse().ok()
}

fn extract_keywords(value: &str) -> Vec<String> {
    const KNOWN_TOPICS: &[&str] = &[
        "冬季",
        "参考",
        "夜景",
        "低照度",
        "调色",
        "教程",
        "配置",
        "失效",
        "删除",
        "城市",
        "摄影",
        "动画",
        "科技",
        "音乐",
        "游戏",
        "生活",
    ];
    let mut keywords = KNOWN_TOPICS
        .iter()
        .filter(|keyword| value.contains(**keyword))
        .map(|keyword| (*keyword).to_string())
        .collect::<Vec<_>>();
    if keywords.is_empty() {
        let cleaned = value
            .replace("取消收藏", " ")
            .replace("加入收藏", " ")
            .replace("添加收藏", " ")
            .replace("清理收藏", " ")
            .replace("分析一下", " ")
            .replace("帮我", " ")
            .replace("收藏夹", " ")
            .replace("这个视频", " ")
            .replace("视频", " ");
        keywords.extend(
            cleaned
                .split(|ch: char| ch.is_whitespace() || matches!(ch, '，' | ',' | '。' | '；' | ';'))
                .map(str::trim)
                .filter(|word| word.chars().count() >= 2)
                .take(8)
                .map(ToOwned::to_owned),
        );
    }
    keywords
}

fn extract_exclusions(value: &str) -> Vec<String> {
    let mut exclusions = Vec::new();
    let mut cursor = value;
    while let Some(start) = cursor.find("mid:") {
        let rest = &cursor[start + 4..];
        let mid = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect::<String>();
        if !mid.is_empty() {
            exclusions.push(format!("mid:{mid}"));
        }
        cursor = rest;
    }
    for marker in ["不要动", "明确排除", "排除", "不要"] {
        if let Some(start) = value.find(marker) {
            let rest = &value[start + marker.len()..];
            let exclusion = rest
                .trim_start_matches(['：', ':', ' ', '，', ','])
                .split(['。', '；', ';', '，', ','])
                .next()
                .unwrap_or_default()
                .trim();
            if exclusion.chars().count() >= 2 {
                exclusions.push(exclusion.to_string());
            }
            break;
        }
    }
    exclusions
}

fn choose_model(provider: &Value, preferred: Option<&str>) -> Option<String> {
    let models = provider["models"].as_array()?;
    if let Some(preferred) = preferred
        && models
            .iter()
            .any(|model| model.as_str() == Some(preferred) || model["id"].as_str() == Some(preferred))
    {
        return Some(preferred.to_string());
    }
    for preferred in ["deepseek-flash", "gpt-5.6-luna", "kimi-k3", "glm-5.3"] {
        if models
            .iter()
            .any(|model| model.as_str() == Some(preferred) || model["id"].as_str() == Some(preferred))
        {
            return Some(preferred.to_string());
        }
    }
    models.iter().find_map(|model| {
        model
            .as_str()
            .map(ToOwned::to_owned)
            .or_else(|| model["id"].as_str().map(ToOwned::to_owned))
    })
}

fn eta_config_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".eta")
        .join("config.json")
}

fn chat_completions_url(base_url: &str) -> Result<String> {
    let base = base_url.trim_end_matches('/');
    let endpoint = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };
    ensure_secure_endpoint(&endpoint)?;
    Ok(endpoint)
}

fn ensure_secure_endpoint(endpoint: &str) -> Result<()> {
    let url = Url::parse(endpoint).with_context(|| format!("Operator sidecar URL 无效：{endpoint}"))?;
    let host = url.host_str().unwrap_or_default();
    let loopback = host == "127.0.0.1" || host == "::1" || host == "localhost";
    ensure!(
        url.scheme() == "https" || (url.scheme() == "http" && loopback),
        "Operator sidecar 只允许 HTTPS 或 loopback HTTP"
    );
    Ok(())
}

fn build_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .read_timeout(Duration::from_secs(60))
        .build()
        .context("创建 Operator sidecar HTTP 客户端失败")
}

fn strip_json_fence(value: &str) -> &str {
    let trimmed = value.trim();
    trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .and_then(|value| value.strip_suffix("```"))
        .map(str::trim)
        .unwrap_or(trimmed)
}

fn truncate(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_endpoint_is_tls_or_loopback() {
        assert!(ensure_secure_endpoint("https://api.example.com/v1/chat/completions").is_ok());
        assert!(ensure_secure_endpoint("http://127.0.0.1:8787/chat").is_ok());
        assert!(ensure_secure_endpoint("http://api.example.com/chat").is_err());
    }

    #[test]
    fn plan_validation_disallows_unknown_tools_and_modes() {
        let mut plan = OperatorPlan {
            mode: "analysis".to_string(),
            title: "fixture".to_string(),
            goal: "fixture".to_string(),
            favorite_action: "none".to_string(),
            search_terms: Vec::new(),
            keywords: Vec::new(),
            exclusions: Vec::new(),
            folder_id: None,
            folder_name: None,
            questions: Vec::new(),
            tool_requests: vec![ToolRequest {
                tool: "videos".to_string(),
                arguments: json!({}),
            }],
        };
        assert!(validate_plan(&plan).is_ok());
        plan.tool_requests[0].tool = "sql".to_string();
        assert!(validate_plan(&plan).is_err());
        plan.tool_requests.clear();
        plan.mode = "multi_agent".to_string();
        assert!(validate_plan(&plan).is_err());
    }

    #[test]
    fn demo_planner_waits_for_folder() {
        let decision = demo_decision(
            &[SidecarMessage {
                role: "user".to_string(),
                content: "把低质量视频取消收藏".to_string(),
            }],
            &json!({}),
            &[],
        )
        .unwrap();
        assert_eq!(decision.plan.mode, "favorite_maintenance");
        assert!(!decision.plan.questions.is_empty());
    }

    #[test]
    fn demo_planner_persists_veto_phrases() {
        let decision = demo_decision(
            &[SidecarMessage {
                role: "user".to_string(),
                content: "清理冬季参考，不要动 Quiet Arcade，mid:990010107".to_string(),
            }],
            &json!({"folderId": 123}),
            &[],
        )
        .unwrap();
        assert_eq!(decision.plan.questions, Vec::<String>::new());
        assert!(decision.plan.exclusions.iter().any(|value| value == "Quiet Arcade"));
        assert!(decision.plan.exclusions.iter().any(|value| value == "mid:990010107"));
    }
}
