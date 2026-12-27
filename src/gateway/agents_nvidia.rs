//! Explicit synthetic NVIDIA NIM probe; no arbitrary prompts or tool execution.
use super::*;

pub(super) const ORIGIN: &str = "https://integrate.api.nvidia.com/";
const ENDPOINT: &str = "https://integrate.api.nvidia.com/v1/chat/completions";

#[derive(Clone)]
pub(super) struct RemoteModel {
    model: String,
    key: String,
}

impl RemoteModel {
    pub(super) fn new(origin: &str, model: &str, key: &str) -> Option<Self> {
        let name = model.strip_prefix("nvidia/")?;
        if origin != ORIGIN
            || name.is_empty()
            || model.len() > 128
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            || !(16..=512).contains(&key.len())
            || !key.bytes().all(|b| b.is_ascii_graphic())
        {
            return None;
        }
        Some(Self {
            model: model.into(),
            key: key.into(),
        })
    }

    fn request(&self, task: Task) -> Value {
        json!({
            "model":self.model,
            "messages":[{"role":"user","content":task.prompt()}],
            "stream":false,"max_tokens":task.max_tokens(),"temperature":0.1
        })
    }

    fn evidence(&self, value: &Value, task: Task) -> Result<Value, ApiError> {
        let choices = value["choices"].as_array().ok_or_else(unavailable)?;
        let tokens = value["usage"]["completion_tokens"]
            .as_u64()
            .filter(|count| (1..=task.max_tokens()).contains(count))
            .ok_or_else(unavailable)?;
        if choices.len() != 1 || value["model"] != self.model || value.get("error").is_some() {
            return Err(unavailable());
        }
        let choice = &choices[0];
        let message = &choice["message"];
        if choice["finish_reason"] != "stop"
            || message["role"] != "assistant"
            || message.get("tool_calls").is_some_and(|calls| {
                !calls.is_null() && !calls.as_array().is_some_and(Vec::is_empty)
            })
            || message
                .get("function_call")
                .is_some_and(|call| !call.is_null())
        {
            return Err(unavailable());
        }
        task.evidence("nvidia", &self.model, message, tokens)
    }

    pub(super) async fn call(&self, task: Task) -> Result<Value, ApiError> {
        let client = crate::security::network::safe_nvidia_client()
            .await
            .map_err(|_| unavailable())?;
        self.exchange(&client, ENDPOINT, task).await
    }

    async fn exchange(
        &self,
        client: &reqwest::Client,
        endpoint: &str,
        task: Task,
    ) -> Result<Value, ApiError> {
        let mut response = client
            .post(endpoint)
            .bearer_auth(&self.key)
            .json(&self.request(task))
            .send()
            .await
            .map_err(|_| unavailable())?;
        cooldown::check_response(&response)?;
        if response.status() != StatusCode::OK
            || response
                .content_length()
                .is_some_and(|length| length > MAX_REPLY as u64)
        {
            return Err(unavailable());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
            if bytes.len().saturating_add(chunk.len()) > MAX_REPLY {
                return Err(unavailable());
            }
            bytes.extend_from_slice(&chunk);
        }
        let value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
        self.evidence(&value, task)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MODEL: &str = "nvidia/nemotron-example";
    const KEY: &str = "test-only-nvidia-key";

    fn reply() -> Value {
        json!({"model":MODEL,"choices":[{"finish_reason":"stop",
            "message":{"role":"assistant","content":MARKER}}],"usage":{"completion_tokens":4}})
    }

    #[test]
    fn exact_origin_model_and_response_are_required() {
        for origin in [
            "http://integrate.api.nvidia.com/",
            "https://integrate.api.nvidia.com.evil.invalid/",
            "https://integrate.api.nvidia.com/v1/chat/completions",
        ] {
            assert!(RemoteModel::new(origin, MODEL, KEY).is_none());
        }
        assert!(RemoteModel::new(ORIGIN, MODEL, "invalid key").is_none());
        assert!(RemoteModel::new(ORIGIN, "other/model", KEY).is_none());
        let model = RemoteModel::new(ORIGIN, MODEL, KEY).unwrap();
        assert!(model.evidence(&reply(), Task::Probe).is_ok());
        let mut value = reply();
        value["choices"][0]["message"]["tool_calls"] = json!([{}]);
        assert!(model.evidence(&value, Task::Probe).is_err());
        let mut value = reply();
        value["usage"]["completion_tokens"] = json!(65);
        assert!(model.evidence(&value, Task::Probe).is_err());
        let mut value = reply();
        value["model"] = json!("other/model");
        assert!(model.evidence(&value, Task::Probe).is_err());
    }

    #[tokio::test]
    async fn isolated_http_contract_uses_only_fixed_synthetic_prompt_and_provider_key() {
        use axum::{routing::post, Router};
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(
                    headers.get("authorization").unwrap().to_str().unwrap(),
                    format!("Bearer {KEY}")
                );
                assert_eq!(body["model"], MODEL);
                assert_eq!(body["max_tokens"], MAX_TOKENS);
                assert_eq!(body["stream"], false);
                assert!(body.get("tools").is_none());
                assert_eq!(body["messages"].as_array().unwrap().len(), 1);
                Json(reply())
            }),
        );
        let (base, task) = crate::router_tests::test_server(app).await;
        let model = RemoteModel::new(ORIGIN, MODEL, KEY).unwrap();
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let result = model
            .exchange(&client, &format!("{base}/v1/chat/completions"), Task::Probe)
            .await
            .unwrap();
        assert_eq!(result["syntheticProbeVerified"], true);
        assert!(!result.to_string().contains(KEY));
        task.abort();
    }
}
