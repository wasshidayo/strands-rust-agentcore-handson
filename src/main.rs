//! Strands Rust SDK (strands 0.1.0) で、実行順を固定したパイプライン形式のワークフローのサンプル。
//!
//! researcher → analyst → writer の順に、前のエージェントの出力を次のエージェントの入力に渡す。
//! OpenTelemetry (`otel` feature) でスパンとメトリクスを出力する。
//!
//! 使い方:
//!   cargo run -- "テーマ"     # CLI として1回実行
//!   cargo run -- serve        # AgentCore Runtime の HTTP 契約で待ち受け (0.0.0.0:8080)
//!
//! 環境変数:
//!   OTEL_EXPORTER_OTLP_ENDPOINT   設定すると OTLP/HTTP でエクスポートする（例: http://localhost:4318）
//!   OTEL_EXPORTER_OTLP_HEADERS    OTLP のヘッダー（CloudWatch 向けの x-aws-log-group など）
//!   OTEL_RESOURCE_ATTRIBUTES      service.name などのリソース属性
//!   STRANDS_OTEL_CONSOLE=1        スパンを標準出力にも出す（動作確認用）
//!   STRANDS_MOCK=1                Bedrock を呼ばずモックモデルで動かす（オフライン確認用）
//!   STRANDS_MODEL_ID              Bedrock のモデルID（デフォルト jp.anthropic.claude-sonnet-4-6）
//!   PORT                          serve の待ち受けポート（デフォルト 8080）
//!
//! 注意: OTEL_SERVICE_NAME は設定しないこと。Rust SDK ではトレーサーのスコープ名が
//! OTEL_SERVICE_NAME で上書きされ、AgentCore が Strands のスパンと認識する
//! "strands-agents" ではなくなる。サービス名は OTEL_RESOURCE_ATTRIBUTES=service.name=... で付ける。

mod server;

use strands::Agent;
use strands::agent::ModelSource;
use strands::telemetry::{MeterConfig, TelemetryExporters, TracerConfig, setup_meter, setup_tracer};
use strands::testing::MockModel;

/// STRANDS_MODEL_ID が未設定のときに使う Bedrock のモデルID。
/// jp. の推論プロファイルは東京 (ap-northeast-1) と大阪 (ap-northeast-3) にだけルーティングされる。
const DEFAULT_MODEL: &str = "jp.anthropic.claude-sonnet-4-6";

const RESEARCHER_PROMPT: &str = "あなたはリサーチャーです。事実のみを簡潔な箇条書きで返してください。";
const ANALYST_PROMPT: &str = "あなたはアナリストです。入力を分析し、論点・メリット・リスクを整理してください。";
const WRITER_PROMPT: &str = "あなたはテクニカルライターです。日本語のMarkdownレポートにまとめてください。";

fn env_flag(key: &str) -> bool {
    matches!(std::env::var(key).as_deref(), Ok("1" | "true"))
}

/// STRANDS_MOCK=1 ならモックモデル、それ以外は Bedrock のモデルID（STRANDS_MODEL_ID）を使う。
fn model_for(name: &str) -> ModelSource {
    if env_flag("STRANDS_MOCK") {
        MockModel::from_turns([format!("({name} のモック応答)")]).into()
    } else {
        std::env::var("STRANDS_MODEL_ID")
            .ok()
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| DEFAULT_MODEL.to_owned())
            .into()
    }
}

/// パイプラインの1ステップを担うエージェントを作る。
fn step_agent(name: &str, prompt: &str, session_id: &str) -> anyhow::Result<Agent> {
    Ok(Agent::builder()
        .model(model_for(name))
        .name(name) // スパン名 `invoke_agent <name>` になる
        .system_prompt(prompt)
        // 全スパンに付く属性。同じパイプライン実行のスパンを session.id でまとめられる
        .trace_attributes([("session.id", session_id), ("workflow.name", "report-pipeline")])
        .printer(false)
        .build()?)
}

/// 1ステップ実行し、最後のメッセージのテキストを返す。
async fn run_step(agent: &mut Agent, input: String) -> anyhow::Result<String> {
    Ok(agent.invoke(input).await?.to_string())
}

/// 調査 → 分析 → 執筆 の順で実行する。リクエストごとに新しいエージェントを作る。
pub async fn pipeline(topic: &str, session_id: &str) -> anyhow::Result<String> {
    let mut researcher = step_agent("researcher", RESEARCHER_PROMPT, session_id)?;
    let mut analyst = step_agent("analyst", ANALYST_PROMPT, session_id)?;
    let mut writer = step_agent("writer", WRITER_PROMPT, session_id)?;

    let facts = run_step(&mut researcher, topic.to_string()).await?;
    let analysis = run_step(&mut analyst, format!("調査結果:\n{facts}")).await?;
    let report = run_step(&mut writer, format!("分析結果:\n{analysis}")).await?;
    Ok(report)
}

fn new_session_id() -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    format!("report-pipeline-{millis}")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // --- OpenTelemetry の設定 ---------------------------------------------------
    let exporters = TelemetryExporters {
        otlp: std::env::var_os("OTEL_EXPORTER_OTLP_ENDPOINT").is_some(),
        console: env_flag("STRANDS_OTEL_CONSOLE"),
    };
    let tracer = setup_tracer(TracerConfig { exporters, ..Default::default() })?;
    let meter = setup_meter(MeterConfig { exporters, ..Default::default() })?;
    tracer.try_init_subscriber()?;

    // --- 実行 --------------------------------------------------------------------
    let arg = std::env::args().nth(1);
    let result = match arg.as_deref() {
        Some("serve") => server::serve().await.map(|()| None),
        other => {
            let topic = other.unwrap_or("Rust製AIエージェントSDKを本番導入する際の判断材料");
            pipeline(topic, &new_session_id()).await.map(Some)
        }
    };

    // 失敗しても、終了前にスパンとメトリクスを確実に送る
    tracer.shutdown()?;
    meter.shutdown()?;

    if let Some(report) = result? {
        println!("{report}");
    }
    Ok(())
}
