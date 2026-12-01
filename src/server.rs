//! Amazon Bedrock AgentCore Runtime 向けのサーバー（公式 AgentCore SDK for Rust を使用）。
//!
//! HTTP の契約（`POST /invocations`, `GET /ping`）、JSON のデコード、セッションIDの取り出し、
//! エラー応答、SIGTERM での停止は `bedrock-agentcore` クレートの `BedrockAgentCoreApp` が担う。
//! ここではリクエストの形とパイプラインの呼び出しだけを書く。
//!
//! リクエストは `{"prompt": "..."}` と `{"input": {"prompt": "..."}}` の両方を受け付ける。
//! 形が合わない本文には SDK が `400 {"error": "Invalid request body format", ...}` を返す。

use std::net::{Ipv4Addr, SocketAddr};

use bedrock_agentcore::RequestContext;
use bedrock_agentcore::runtime::BedrockAgentCoreApp;
use serde::{Deserialize, Serialize};

/// `/invocations` の本文。
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum InvocationRequest {
    Flat { prompt: String },
    Nested { input: InputBody },
}

#[derive(Debug, Deserialize)]
struct InputBody {
    prompt: String,
}

impl InvocationRequest {
    fn into_prompt(self) -> String {
        match self {
            Self::Flat { prompt } | Self::Nested { input: InputBody { prompt } } => prompt,
        }
    }
}

/// `/invocations` の応答。SDK が JSON にして返す。
#[derive(Debug, Serialize)]
struct InvocationResponse {
    response: String,
    status: &'static str,
}

/// SDK から呼ばれるハンドラー。`Err` を返すと SDK が `500 {"error": "<メッセージ>"}` を返す。
async fn invocations(
    request: InvocationRequest,
    ctx: RequestContext,
) -> anyhow::Result<InvocationResponse> {
    // Runtime のセッションIDをスパンの session.id に使う
    let report = crate::pipeline(&request.into_prompt(), ctx.session_id()).await?;
    Ok(InvocationResponse { response: report, status: "success" })
}

pub async fn serve() -> anyhow::Result<()> {
    // SDK の既定はコンテナ外だと 127.0.0.1 で待ち受けるため、Runtime 上でも確実に
    // 外から届くよう 0.0.0.0 を明示する（ポートは PORT、既定 8080）
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);
    let addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
    eprintln!("listening on {addr}");

    BedrockAgentCoreApp::builder()
        .invocation(invocations)
        .bind(addr)
        .build()?
        .run()
        .await?;
    Ok(())
}
