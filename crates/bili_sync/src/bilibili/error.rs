use thiserror::Error;

#[derive(Error, Debug, Clone)]
pub enum BiliError {
    #[error("response missing 'code' field, full response: {0}")]
    InvalidResponse(String),
    #[error("API returned error code {code}, full response: {response}")]
    ErrorResponse {
        code: i64,
        message: Option<String>,
        response: String,
    },
    #[error("risk control triggered by server, full response: {0}")]
    RiskControlOccurred(String),
    #[error("risk control cooldown is active for another {0} seconds")]
    RiskControlCooldown(u64),
    #[error("invalid HTTP response code {0}, reason: {1}")]
    InvalidStatusCode(u16, &'static str),
    #[error("no video streams available (may indicate risk control)")]
    VideoStreamsEmpty,
}

impl BiliError {
    pub fn is_risk_control_related(&self) -> bool {
        matches!(
            self,
            BiliError::RiskControlOccurred(_)
                | BiliError::RiskControlCooldown(_)
                | BiliError::VideoStreamsEmpty
                | BiliError::InvalidStatusCode(_, _)
        ) || matches!(self, BiliError::ErrorResponse { code: -403, .. })
    }

    pub fn is_common_error(&self) -> bool {
        if let BiliError::ErrorResponse { code, message, .. } = self {
            for pair in [(-503, "服务暂不可用"), (-504, "服务调用超时")] {
                if *code == pair.0 && message.as_ref().is_some_and(|m| m == pair.1) {
                    return true;
                }
            }
        }
        false
    }

    /// 62012 也可能对应「当前稿件up主设置为仅自见」，纯数字提示不能证明删除。
    pub fn is_video_not_found(&self) -> bool {
        let Self::ErrorResponse { code, message, .. } = self else {
            return false;
        };
        let message = message.as_deref().unwrap_or_default();
        if ["不可见", "仅自见", "仅自己可见", "仅作者可见", "私密", "隐藏"]
            .iter()
            .any(|hint| message.contains(hint))
        {
            return false;
        }
        match *code {
            -404 => true,
            62012 => ["已删除", "已被删除", "已被作者删除", "已被UP主删除"]
                .iter()
                .any(|hint| message.contains(hint)),
            _ => false,
        }
    }

    /// 明确不可用的视频可标记失效；网络、权限和风控错误不属于视频失效。
    pub fn is_video_unavailable(&self) -> bool {
        matches!(
            self,
            Self::ErrorResponse {
                code: -404 | 62012 | 62002,
                ..
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bilibili::Validate;

    #[test]
    fn json_access_denied_stops_the_round_like_http_access_denied() {
        // B 站也会通过 HTTP 200 的 JSON code 返回访问受限，不能继续请求后面的源。
        let error = serde_json::json!({"code": -403, "message": "访问权限不足"})
            .validate()
            .unwrap_err();
        assert!(error.downcast_ref::<BiliError>().unwrap().is_risk_control_related());
    }

    #[test]
    fn visibility_hints_never_confirm_deletion_or_override_risk_control() {
        for (code, message, unavailable, deleted) in [
            (-404, "作者设置为不可见", true, false),
            (62012, "仅自己可见", true, false),
            (62012, "当前稿件up主设置为仅自见", true, false),
            (-404, "当前稿件up主设置为仅自见", true, false),
            (62012, "62012", true, false),
            (62012, "稿件已删除", true, true),
            (62002, "稿件不可见", true, false),
            (-403, "稿件不可见", false, false),
            (-503, "稿件已删除", false, false),
        ] {
            let err = serde_json::json!({"code":code,"message":message})
                .validate()
                .unwrap_err();
            let err = err.downcast_ref::<BiliError>().unwrap();
            assert_eq!(err.is_video_unavailable(), unavailable);
            assert_eq!(err.is_video_not_found(), deleted);
        }
    }

    #[test]
    fn invisible_videos_are_unavailable_but_not_deleted() {
        for (code, unavailable, deleted) in [
            (62002, true, false),
            (-404, true, true),
            (62012, true, false),
            (-403, false, false),
            (-503, false, false),
        ] {
            let error = BiliError::ErrorResponse {
                code,
                message: None,
                response: "{}".into(),
            };
            assert_eq!(error.is_video_unavailable(), unavailable, "code {code}");
            assert_eq!(error.is_video_not_found(), deleted, "code {code}");
        }
    }

    #[test]
    fn unknown_and_non_json_errors_never_become_video_availability_failures() {
        for code in [
            i64::MIN,
            -10_000,
            -504,
            -503,
            -500,
            -403,
            -1,
            0,
            1,
            404,
            62_001,
            62_003,
            62_011,
            62_013,
            i64::MAX,
        ] {
            let error = BiliError::ErrorResponse {
                code,
                message: None,
                response: "{}".into(),
            };
            assert!(!error.is_video_unavailable(), "code {code}");
            assert!(!error.is_video_not_found(), "code {code}");
        }

        for (error, risk_control) in [
            (BiliError::InvalidResponse("{}".into()), false),
            (BiliError::RiskControlOccurred("blocked".into()), true),
            (BiliError::InvalidStatusCode(403, "Forbidden"), true),
            (BiliError::VideoStreamsEmpty, true),
        ] {
            assert_eq!(error.is_risk_control_related(), risk_control, "{error:?}");
            assert!(!error.is_video_unavailable(), "{error:?}");
            assert!(!error.is_video_not_found(), "{error:?}");
        }

        let common = BiliError::ErrorResponse {
            code: -503,
            message: Some("服务暂不可用".into()),
            response: "{}".into(),
        };
        let same_code_with_unknown_message = BiliError::ErrorResponse {
            code: -503,
            message: Some("other failure".into()),
            response: "{}".into(),
        };
        assert!(common.is_common_error());
        assert!(!same_code_with_unknown_message.is_common_error());
    }
}
