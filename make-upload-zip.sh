#!/usr/bin/env bash
# S3 にアップロードする zip を作る（ファイルは zip のルートに置く。CodeBuild の S3 ソース用）。
#   ./make-upload-zip.sh            -> ../strands-workflow-sample.zip
set -euo pipefail
cd "$(dirname "$0")"
OUT="../strands-workflow-sample.zip"
rm -f "$OUT"
zip -q -r "$OUT" Cargo.toml Cargo.lock rust-toolchain.toml Dockerfile .dockerignore buildspec.yml src
unzip -l "$OUT"
echo "created: $(cd .. && pwd)/strands-workflow-sample.zip"
