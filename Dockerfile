# Amazon Bedrock AgentCore Runtime 用のコンテナイメージ（linux/arm64）
#
# ARM64 のホスト（CodeBuild の ARM 環境、Apple Silicon の Mac）でビルドすること。
# x86_64 のホストでは:  docker buildx build --platform linux/arm64 -t strands-workflow-sample .

# ---- build ----------------------------------------------------------------------
FROM public.ecr.aws/docker/library/rust:1.96-slim-bookworm AS builder
WORKDIR /app

# 依存だけ先にビルドしてレイヤーキャッシュを効かせる
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
RUN mkdir src && echo "fn main() {}" > src/main.rs \
    && cargo build --release --locked \
    && rm -rf src

COPY src ./src
RUN touch src/main.rs && cargo build --release --locked

# ---- runtime --------------------------------------------------------------------
FROM public.ecr.aws/docker/library/debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 agent

COPY --from=builder /app/target/release/strands-workflow-sample /usr/local/bin/agent

USER agent
ENV PORT=8080
EXPOSE 8080
CMD ["agent", "serve"]
