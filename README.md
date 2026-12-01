# strands-workflow-sample

Strands Rust SDK (`strands` 0.1.0, developer preview) を使った、実行順固定のパイプライン型マルチエージェントのサンプル。

```
researcher ──▶ analyst ──▶ writer
 (調査)          (分析)       (執筆)
```

- OpenTelemetry (`otel` feature) でスパン／メトリクスを出力
- 公式の [Amazon Bedrock AgentCore SDK for Rust](https://github.com/aws/bedrock-agentcore-sdk-rust)（`bedrock-agentcore` 0.1.0）で AgentCore Runtime の HTTP 契約（`POST /invocations`, `GET /ping`, `0.0.0.0:8080`）を提供

> `strands` と `bedrock-agentcore` はどちらも 0.1.0 で、今後の更新で API が変わる可能性があります。

## 必要なもの

- Rust 1.96 以上（`rust-toolchain.toml` で固定）
- 実行時は AWS 認証情報と Bedrock のモデル `jp.anthropic.claude-sonnet-4-6` へのアクセス権

## ローカル実行

```bash
# CLI として1回実行
cargo run -- "Rust製AIエージェントSDKの本番導入"

# AWS なしで動作確認（モックモデル + スパンを標準出力へ）
STRANDS_MOCK=1 STRANDS_OTEL_CONSOLE=1 cargo run -- "テスト"

# AgentCore Runtime と同じ HTTP サーバーとして起動
STRANDS_MOCK=1 cargo run -- serve
curl localhost:8080/ping
curl -X POST localhost:8080/invocations \
  -H 'Content-Type: application/json' \
  -H 'X-Amzn-Bedrock-AgentCore-Runtime-Session-Id: local-session-0123456789abcdef0123456' \
  -d '{"prompt": "Rust製AIエージェントSDKの本番導入"}'
```

### HTTP 仕様

| エンドポイント | 内容 |
|---|---|
| `GET /ping` | `{"status":"Healthy","time_of_last_update":...}`（SDK が応答） |
| `POST /invocations` | `{"prompt": "..."}` または `{"input": {"prompt": "..."}}` を受け取り、`{"response": "<レポート>", "status": "success"}` を返す |

- `X-Amzn-Bedrock-AgentCore-Runtime-Session-Id` ヘッダー（または本文の `sessionId`）が **必須** です。Runtime からの呼び出しには必ず付きますが、ローカルで curl するときは付けてください（ないと `400`）。値は全スパンの `session.id` 属性に入ります。
- `Content-Type` は確認されません。本文が JSON でなければ `400 Invalid JSON`、形が合わなければ `400 Invalid request body format`、パイプラインが失敗すると `500` が返ります。

## 環境変数

| 変数 | 説明 |
|---|---|
| `OTEL_EXPORTER_OTLP_ENDPOINT` | 設定すると OTLP/HTTP でエクスポート |
| `OTEL_EXPORTER_OTLP_HEADERS` | OTLP ヘッダー（例: `x-aws-log-group=...,x-aws-log-stream=...`） |
| `OTEL_RESOURCE_ATTRIBUTES` | `service.name=report-pipeline` などのリソース属性 |
| `STRANDS_OTEL_CONSOLE=1` | スパンを標準出力にも出す |
| `STRANDS_MOCK=1` | Bedrock を呼ばずモックモデルで動かす |
| `STRANDS_MODEL_ID` | Bedrock のモデルID（デフォルト `jp.anthropic.claude-sonnet-4-6`） |
| `PORT` | `serve` の待ち受けポート（デフォルト 8080） |

> **`OTEL_SERVICE_NAME` は設定しないでください。**
> Rust SDK ではトレーサーの Instrumentation Scope 名が `OTEL_SERVICE_NAME` で上書きされ、
> AgentCore が Strands のスパンとして認識する `strands-agents` ではなくなります。
> サービス名は `OTEL_RESOURCE_ATTRIBUTES=service.name=...` で付けてください（scope 名は `strands-agents` のまま）。

## AgentCore Runtime へのデプロイ（未検証）

ローカルに Docker がない場合は、コンソールと CodeBuild でビルドする [HANDSON.md](HANDSON.md) の手順を使ってください。

```bash
REGION=ap-northeast-1
ACCOUNT=$(aws sts get-caller-identity --query Account --output text)
REPO=strands-workflow-sample
IMAGE=$ACCOUNT.dkr.ecr.$REGION.amazonaws.com/$REPO:latest

# 1. ECR リポジトリ作成とログイン
aws ecr create-repository --repository-name $REPO --region $REGION
aws ecr get-login-password --region $REGION \
  | docker login --username AWS --password-stdin $ACCOUNT.dkr.ecr.$REGION.amazonaws.com

# 2. ARM64 イメージをビルドして push
docker buildx build --platform linux/arm64 -t $IMAGE --push .

# 3. Runtime 作成（実行ロールは事前に作成しておく）
aws bedrock-agentcore-control create-agent-runtime \
  --region $REGION \
  --agent-runtime-name strands_workflow_sample \
  --role-arn arn:aws:iam::$ACCOUNT:role/AgentCoreRuntimeExecutionRole \
  --agent-runtime-artifact "{\"containerConfiguration\": {\"containerUri\": \"$IMAGE\"}}" \
  --network-configuration '{"networkMode": "PUBLIC"}'
```

実行ロールには少なくとも次の権限が必要です（詳細は AgentCore の runtime-permissions ドキュメントを参照）。

- ECR からのイメージ取得（`ecr:BatchGetImage`, `ecr:GetDownloadUrlForLayer`, `ecr:GetAuthorizationToken`）
- Bedrock のモデル呼び出し（`bedrock:InvokeModel`, `bedrock:InvokeModelWithResponseStream`）
- CloudWatch Logs / X-Ray への書き込み（オブザーバビリティを使う場合）

### オブザーバビリティ（AgentCore Evaluations 向け）

AgentCore Runtime が自動で入れる ADOT の計装は Python 向けのため、Rust では本サンプルの OTEL 設定で送信します。
CloudWatch の OTLP エンドポイントは SigV4 署名が必要なため、ADOT Collector を中継させる構成が現実的です（未検証）。
CloudWatch Transaction Search の有効化も必要です。

## 参考

- [AgentCore: HTTP protocol contract](https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/runtime-http-protocol-contract.html)
- [AgentCore: Getting started with a custom agent](https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/getting-started-custom.html)
- [AgentCore: Configure observability](https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/observability-configure.html)
- [docs.rs: strands::telemetry](https://docs.rs/strands/0.1.0/strands/telemetry/index.html)
