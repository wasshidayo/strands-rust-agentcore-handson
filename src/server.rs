//! Amazon Bedrock AgentCore Runtime の HTTP 契約を満たすサーバー。
//!
//! - `POST /invocations` : JSON を受け取り、パイプラインを実行して JSON で返す
//! - `GET  /ping`        : `{"status":"Healthy"}` を返す
//! - 待ち受け `0.0.0.0:8080`（PORT 環境変数で変更可）
//!
//! リクエストは `{"prompt": "..."}` と `{"input": {"prompt": "..."}}` の両方を受け付ける
//! （AgentCore のドキュメント内で両方の形が使われているため）。

use axum::Json;
use axum::body::Bytes;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::{Value, json};

/// AgentCore Runtime がセッションごとに付けるヘッダー。
const SESSION_HEADER: &str = "x-amzn-bedrock-agentcore-runtime-session-id";

#[derive(Debug, Deserialize)]
struct InvocationRequest {
    prompt: Option<String>,
    input: Option<InputBody>,
}

#[derive(Debug, Deserialize)]
struct InputBody {
    prompt: Option<String>,
}

impl InvocationRequest {
    fn prompt(self) -> Option<String> {
        self.prompt
            .or_else(|| self.input.and_then(|input| input.prompt))
            .filter(|p| !p.trim().is_empty())
    }
}

async fn ping() -> Json<Value> {
    Json(json!({ "status": "Healthy" }))
}

async fn invocations(headers: HeaderMap, body: Bytes) -> (StatusCode, Json<Value>) {
    // InvokeAgentRuntime は --content-type を省略すると application/json 以外で届くため、
    // axum の Json 抽出（Content-Type が違うと 415）を使わず、本文をそのまま JSON として読む
    let request: InvocationRequest = match serde_json::from_slice(&body) {
        Ok(request) => request,
        Err(error) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "status": "error", "error": format!("invalid JSON body: {error}") })),
            );
        }
    };
    let Some(prompt) = request.prompt() else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "status": "error", "error": "prompt is required" })),
        );
    };

    // Runtime のセッションIDをスパンの session.id に使う（なければ生成）
    let session_id = headers
        .get(SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .unwrap_or_else(crate::new_session_id);

    match crate::pipeline(&prompt, &session_id).await {
        Ok(report) => (
            StatusCode::OK,
            Json(json!({ "response": report, "status": "success" })),
        ),
        Err(error) => {
            eprintln!("pipeline failed (session {session_id}): {error:#}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "status": "error", "error": error.to_string() })),
            )
        }
    }
}

/// SIGTERM（コンテナ停止）または Ctrl-C で終了する。
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}

pub async fn serve() -> anyhow::Result<()> {
    let port = std::env::var("PORT").unwrap_or_else(|_| "8080".into());
    let app = Router::new()
        .route("/ping", get(ping))
        .route("/invocations", post(invocations));

    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}")).await?;
    eprintln!("listening on {}", listener.local_addr()?);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}
