use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use anyhow::{Result, bail};
use chrono::Utc;
use leaky_bucket::RateLimiter;
use parking_lot::Once;
use reqwest::{Method, header};
use ua_generator::ua;

use crate::bilibili::credential::WbiImg;
use crate::bilibili::{BiliError, Credential};
use crate::config::{RateLimit, VersionedCache};

// 一个对 reqwest::Client 的简单封装，用于 Bilibili 请求
#[derive(Clone)]
pub struct Client(reqwest::Client);

impl Client {
    pub fn new() -> Self {
        static INIT: Once = Once::new();
        INIT.call_once(|| {
            rustls::crypto::ring::default_provider()
                .install_default()
                .expect("Failed to install rustls crypto provider");
        });
        // 正常访问 api 所必须的 header，作为默认 header 添加到每个请求中
        let mut headers = header::HeaderMap::new();
        headers.insert(
            header::USER_AGENT,
            header::HeaderValue::from_static(ua::spoof_chrome_ua()),
        );
        headers.insert(
            header::REFERER,
            header::HeaderValue::from_static("https://www.bilibili.com/"),
        );
        Self(
            reqwest::Client::builder()
                .default_headers(headers)
                .gzip(true)
                .connect_timeout(std::time::Duration::from_secs(10))
                .read_timeout(std::time::Duration::from_secs(10))
                .build()
                .expect("failed to build reqwest client"),
        )
    }

    // a wrapper of reqwest::Client::request to add credential to the request
    pub fn request(&self, method: Method, url: &str, credential: Option<&Credential>) -> reqwest::RequestBuilder {
        let mut req = self.0.request(method, url);
        // 如果有 credential，会将其转换成 cookie 添加到请求的 header 中
        if let Some(credential) = credential {
            req = req.header(
                header::COOKIE,
                format!(
                    "buvid3={}; SESSDATA={}; bili_jct={}; DedeUserID={}",
                    credential.buvid3, credential.sessdata, credential.bili_jct, credential.dedeuserid
                ),
            );
        }
        req
    }
}

// clippy 建议实现 Default trait
impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

enum Limiter {
    Latest(VersionedCache<Option<RateLimiter>>),
    Snapshot(Arc<Option<RateLimiter>>),
}

pub struct BiliClient {
    pub client: Client,
    limiter: Limiter,
    operation_limiters: Arc<OperationLimiters>,
    risk_control: RiskControl,
}

impl BiliClient {
    pub fn new() -> Self {
        let client = Client::new();
        let limiter = Limiter::Latest(
            VersionedCache::new(|config| {
                Ok(config
                    .concurrent_limit
                    .rate_limit
                    .as_ref()
                    .map(|RateLimit { limit, duration }| {
                        RateLimiter::builder()
                            .initial(*limit)
                            .refill(*limit)
                            .max(*limit)
                            .interval(Duration::from_millis(*duration))
                            .build()
                    }))
            })
            .expect("failed to create rate limiter"),
        );
        Self {
            client,
            limiter,
            operation_limiters: Arc::new(OperationLimiters::new()),
            risk_control: RiskControl::default(),
        }
    }

    /// 获取当前 BiliClient 的快照，快照中的限流器固定不变
    pub fn snapshot(&self) -> Result<Self> {
        let Limiter::Latest(inner) = &self.limiter else {
            // 语法上没问题，但语义上不允许对快照进行快照
            bail!("cannot snapshot a snapshot BiliClient");
        };
        Ok(Self {
            client: self.client.clone(),
            limiter: Limiter::Snapshot(inner.snapshot()),
            operation_limiters: self.operation_limiters.clone(),
            risk_control: self.risk_control.clone(),
        })
    }

    /// 获取一个预构建的请求，通过该方法获取请求时会检查并等待速率限制
    pub async fn request(&self, method: Method, url: &str, credential: &Credential) -> reqwest::RequestBuilder {
        match &self.limiter {
            Limiter::Latest(inner) => {
                if let Some(limiter) = inner.read().as_ref() {
                    limiter.acquire_one().await;
                }
            }
            Limiter::Snapshot(inner) => {
                if let Some(limiter) = inner.as_ref() {
                    limiter.acquire_one().await;
                }
            }
        }
        self.client.request(method, url, Some(credential))
    }

    /// 同时获取通用预算和操作预算；clone / snapshot 共享同一组预算。
    pub async fn request_for(
        &self,
        operation: BiliOperation,
        method: Method,
        url: &str,
        credential: &Credential,
    ) -> Result<reqwest::RequestBuilder> {
        self.ensure_not_cooling_down()?;
        self.operation_limiters.acquire(operation).await;
        self.operation_limiters.acquire(BiliOperation::General).await;
        self.ensure_not_cooling_down()?;
        Ok(self.client.request(method, url, Some(credential)))
    }

    pub fn note_risk_error(&self, error: &anyhow::Error) {
        if error
            .downcast_ref::<BiliError>()
            .is_some_and(BiliError::is_risk_control_related)
        {
            self.risk_control.trip();
        }
    }

    pub fn risk_cooldown_seconds(&self) -> u64 {
        self.risk_control.remaining_seconds()
    }

    fn ensure_not_cooling_down(&self) -> Result<()> {
        let remaining = self.risk_control.remaining_seconds();
        if remaining > 0 {
            bail!(BiliError::RiskControlCooldown(remaining));
        }
        Ok(())
    }

    /// 检查并刷新 Credential，不需要刷新返回 Ok(None)，需要刷新返回 Ok(Some(new_credential))
    pub async fn check_refresh(&self, credential: &Credential) -> Result<Option<Credential>> {
        if !credential.need_refresh(&self.client).await? {
            return Ok(None);
        }
        Ok(Some(credential.refresh(&self.client).await?))
    }

    /// 获取 wbi img，用于生成请求签名
    pub async fn wbi_img(&self, credential: &Credential) -> Result<WbiImg> {
        credential.wbi_img(&self.client).await
    }

    pub fn inner_client(&self) -> &reqwest::Client {
        &self.client.0
    }
}

pub const SEARCH_INTERVAL_MS: u64 = 800;
pub const DETAIL_INTERVAL_MS: u64 = 600;
pub const FRAME_INTERVAL_MS: u64 = 1_000;
pub const FAVORITE_READ_INTERVAL_MS: u64 = 500;
pub const FAVORITE_WRITE_INTERVAL_MS: u64 = 1_000;
pub const RISK_CONTROL_COOLDOWN_SECONDS: i64 = 10 * 60;
pub const MAX_FAVORITE_WRITE_BATCH: usize = 5;

const _: () = {
    assert!(SEARCH_INTERVAL_MS >= 800);
    assert!(DETAIL_INTERVAL_MS >= 600);
    assert!(FAVORITE_WRITE_INTERVAL_MS >= 1_000);
    assert!(MAX_FAVORITE_WRITE_BATCH == 5);
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BiliOperation {
    General,
    Search,
    Detail,
    Frame,
    FavoriteRead,
    FavoriteWrite,
}

struct OperationLimiters {
    general: RateLimiter,
    search: RateLimiter,
    detail: RateLimiter,
    frame: RateLimiter,
    favorite_read: RateLimiter,
    favorite_write: RateLimiter,
}

impl OperationLimiters {
    fn new() -> Self {
        Self {
            general: operation_limiter(100),
            search: operation_limiter(SEARCH_INTERVAL_MS),
            detail: operation_limiter(DETAIL_INTERVAL_MS),
            frame: operation_limiter(FRAME_INTERVAL_MS),
            favorite_read: operation_limiter(FAVORITE_READ_INTERVAL_MS),
            favorite_write: operation_limiter(FAVORITE_WRITE_INTERVAL_MS),
        }
    }

    async fn acquire(&self, operation: BiliOperation) {
        let limiter = match operation {
            BiliOperation::General => &self.general,
            BiliOperation::Search => &self.search,
            BiliOperation::Detail => &self.detail,
            BiliOperation::Frame => &self.frame,
            BiliOperation::FavoriteRead => &self.favorite_read,
            BiliOperation::FavoriteWrite => &self.favorite_write,
        };
        limiter.acquire_one().await;
    }
}

fn operation_limiter(interval_ms: u64) -> RateLimiter {
    RateLimiter::builder()
        .initial(1)
        .refill(1)
        .max(1)
        .interval(Duration::from_millis(interval_ms))
        .build()
}

#[derive(Clone, Default)]
struct RiskControl {
    cooldown_until_epoch: Arc<AtomicI64>,
}

impl RiskControl {
    fn trip(&self) {
        let until = Utc::now().timestamp() + RISK_CONTROL_COOLDOWN_SECONDS;
        self.cooldown_until_epoch.fetch_max(until, Ordering::SeqCst);
    }

    fn remaining_seconds(&self) -> u64 {
        self.cooldown_until_epoch
            .load(Ordering::SeqCst)
            .saturating_sub(Utc::now().timestamp())
            .max(0) as u64
    }
}

#[cfg(test)]
mod operator_budget_tests {
    use super::*;

    #[test]
    fn operator_budgets_keep_required_minimum_intervals() {
        assert_eq!(MAX_FAVORITE_WRITE_BATCH, 5);
    }

    #[test]
    fn risk_cooldown_fails_closed_and_expires_by_time() {
        let risk = RiskControl::default();
        assert_eq!(risk.remaining_seconds(), 0);
        risk.trip();
        assert!(risk.remaining_seconds() > 0);
        risk.cooldown_until_epoch.store(0, Ordering::SeqCst);
        assert_eq!(risk.remaining_seconds(), 0);
    }
}
