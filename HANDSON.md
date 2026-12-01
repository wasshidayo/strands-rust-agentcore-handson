# ハンズオン: Rust 版 Strands エージェントを AgentCore Runtime で動かす（マネジメントコンソール版）

ローカルに Docker がなくても、**ブラウザ（AWS マネジメントコンソール + CloudShell）だけ**で試せる手順です。

> ECR のコンソールには Docker イメージを直接アップロードする機能がありません（push は `docker push` のみ）。
> そこで **ソース一式を zip で S3 にアップロード → CodeBuild（ARM）でイメージをビルドして ECR に push** という流れにします。

```
[手元PC] zip ──(コンソールでアップロード)──▶ [S3]
                                              │
                                              ▼
                                   [CodeBuild (ARM64)] docker build & push
                                              │
                                              ▼
                                           [ECR] ──▶ [AgentCore Runtime] ──▶ [Bedrock]
                                                              ▲
                                            [CloudShell] invoke-agent-runtime
```

> **注意**
> - Rust 版 Strands（`strands` 0.1.0）は developer preview で、AgentCore Runtime の公式サポート対象としては記載されていません。
>   本手順は「custom agent（任意のコンテナ）」として動かすもので、作成者もまだ実環境では通しで実行していません。
> - コンソールの画面表記は変わることがあります。見つからない項目は近い名前のものを選んでください。
> - CodeBuild・AgentCore Runtime・Bedrock の利用料金がかかります。最後に「後片付け」を必ず行ってください。

---

## 0. 準備

| 項目 | 値（本手順の例） |
|---|---|
| リージョン | `ap-northeast-1`（東京）。マネコン右上のリージョンを **アジアパシフィック (東京)** にし、**全手順で東京リージョン**を使う |
| アップロードする zip | `strands-workflow-sample.zip`（`./make-upload-zip.sh` で作成。ファイルが zip のルートにあること） |
| ECR リポジトリ名 | `strands-workflow-sample`（`buildspec.yml` の `IMAGE_REPO_NAME` と一致させる） |
| Runtime 名 | `strands_workflow_sample`（英数字とアンダースコアのみ） |

zip の中身（ルート直下にこれらが並んでいること）:

```
Cargo.toml  Cargo.lock  rust-toolchain.toml  Dockerfile  .dockerignore  buildspec.yml  src/
```

---

## 1. ECR リポジトリを作る

1. コンソールで **Amazon ECR** を開く → **プライベートリポジトリ** → **リポジトリを作成**
2. リポジトリ名: `strands-workflow-sample`
3. その他はデフォルトのまま **作成**(右下)
4. 画面遷移後、作成したリポジトリの **URI** をメモ（例: `123456789012.dkr.ecr.ap-northeast-1.amazonaws.com/strands-workflow-sample`）

---

## 2. S3 に zip をアップロードする

1. コンソールで**Amazon S3**を開く → **バケットを作成** ※AgentCore用の汎用バケットがある場合もバケットは新しく作成してください。最後の後片付け作業を統一するためです。
   - バケット名: 例 `strands-handson-<アカウントID>`（世界で一意） ※アカウントIDはマネコン右上のユーザー名をクリックすると表示されます。
   - リージョン: 手順 0 と同じ ※私が実施した際は表示されませんでした。
2. 作成したバケットを開き **アップロード** → ファイルを追加 → `strands-workflow-sample.zip` を追加 → **アップロード**

> コードを変更したら、zip を作り直して **同じ名前で上書きアップロード** → 手順 3-4 の「ビルドを開始」をやり直すだけで更新できます。

---

## 3. CodeBuild でイメージをビルドして ECR に push する

### 3-1. ビルドプロジェクトを作る

コンソールで**AWS CodeBuild**を開く → **ビルドプロジェクト** → **プロジェクトを作成する(ビルドプロジェクトを作成する)**

| 項目 | 設定 |
|---|---|
| プロジェクト名 | `strands-workflow-sample-build` |
| ソースプロバイダ | **Amazon S3** | ※ソース 1 - プライマリみたいな表記がある項目です。
| バケット | `strands-handson-<アカウントID>`（手順 2 で作成したバケット） |
| S3 オブジェクトキー | `strands-workflow-sample.zip` |
| コンピューティング | EC2 |
| 環境イメージ | **マネージド型イメージ** |
| オペレーティングシステム / 環境タイプ | Amazon Linux / **ARM**（`Linux` のままだと x86_64 になり、手順 3-3 のビルドが `exec format error` で失敗する） |
| イメージ | `aws/codebuild/amazonlinux-aarch64-standard:4.0`（一覧にある最新の aarch64 イメージ） | ※デフォルト値は x86 用のことがあるため、名前に **`aarch64`** が入っているか必ず確認してください。
| サービスロール | **新しいサービスロール**（名前をメモ） | メモにロール名をコピペしておいてください。
| **特権付与（Privileged）** | **有効にする**（Docker イメージのビルドに必要） | ※環境内の追加設定にあります。
| コンピューティングサイズ | 4 vCPU / 8 GB 以上を推奨（Rust のリリースビルドはメモリと時間を使う） | ※上記特権付与と同じ追加設定にあります。
| ビルド仕様 | **buildspec ファイルを使用する**（zip 内の `buildspec.yml` が使われる） |
| タイムアウト | 30〜60 分程度に延ばしておくと安心 | ※デフォルトで記入されてると思います。変更したい場合は上記特権付与と同じ追加設定にあります。

**ビルドプロジェクトを作成** をクリック。

### 3-2. CodeBuild のサービスロールに ECR push 権限を付ける

1. **IAM** → **アクセス管理>ロール** → 3-1のサービスロール項目で作られたサービスロール（例：`codebuild-strands-workflow-sample-build-service-role` など）を開く
2. **アクセス管理>ロール**で作成したサービスロール名を開く → **許可>許可**を追加をクリック → **インラインポリシーを作成** → **ポリシーエディタ**をJSONに変更して に以下（`<リージョン>` と `<アカウントID>` を置き換え）

```json
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Effect": "Allow",
      "Action": "ecr:GetAuthorizationToken",
      "Resource": "*"
    },
    {
      "Effect": "Allow",
      "Action": [
        "ecr:BatchCheckLayerAvailability",
        "ecr:InitiateLayerUpload",
        "ecr:UploadLayerPart",
        "ecr:CompleteLayerUpload",
        "ecr:PutImage"
      ],
      "Resource": "arn:aws:ecr:<リージョン>:<アカウントID>:repository/strands-workflow-sample"
    }
  ]
}
```

3. ポリシー名: `ecr-push-strands-workflow-sample` → **ポリシーの作成**

### 3-3. ビルドを実行する

1. CodeBuild/ビルドプロジェクトに戻り **ビルドを開始**
2. **ビルドログ** を確認。初回は依存クレートのコンパイルで 5〜10 分程度かかります
3. 成功すると最後に `IMAGE_URI=<<リポジトリURI>:latest>` が出力されます
4. ECR のリポジトリを開き、`latest` タグのイメージがあることを確認

> **失敗したときのよくある原因**
> - `Cannot connect to the Docker daemon` → 特権付与が無効
> - `denied: User ... is not authorized to perform: ecr:...` → 3-2 のポリシー不足
> - `YAML_FILE_ERROR` / buildspec が見つからない → zip のルートに `buildspec.yml` がない（フォルダごと zip している）
> - ビルドログの最初に `CodeBuild の環境タイプが ARM ではありません`、または `exec format error` → 環境タイプが ARM になっていない。プロジェクトの **編集 → 環境** で環境タイプを **ARM**、イメージを **aarch64** のものに変更して再ビルド

---

## 4. AgentCore Runtime を作る（まずはモックモデルで）

最初は Bedrock を呼ばない **モックモードで**、コンテナが Runtime 上で正しく動くかだけ確認します。

1. **Amazon Bedrock AgentCore** → **概要>Create a runtime aget** → **ランタイムを作成** → **Host agent / Create runtime**
2. 設定:

| 項目 | 設定 |
|---|---|
| 名前 | `strands_workflow_sample` |
| エージェントのソース | **コンテナイメージ（ECR）** → 手順 1 の URI + `:latest` |
| 実行ロール（Permissions） | **新しいサービスロールを作成**（Role nameをメモ） | ※Permissions>IAMアクセス許可をデフォルトロールを作成
| プロトコル | HTTP | ※インバウンド認証>プロトコル
| ネットワーク | Public | ※高度な設定>セキュリティ
| 環境変数（Advanced configurations にある場合） | `STRANDS_MOCK` = `1` | ※高度な設定>環境変数

3. **Create runtime** → ステータスが **アクティブ** になるまで待つ
4. 設定>ランタイムの詳細の **ランタイム ARN** をメモ

> コンソールに環境変数の欄が見つからない場合は、CloudShell から次のように作成できます（コンソールで作成する代わり）。
>
> ```bash
> aws bedrock-agentcore-control create-agent-runtime \
>   --region ap-northeast-1 \
>   --agent-runtime-name strands_workflow_sample \
>   --role-arn arn:aws:iam::<アカウントID>:role/<実行ロール名> \
>   --agent-runtime-artifact '{"containerConfiguration":{"containerUri":"<ECRのURI>:latest"}}' \
>   --network-configuration '{"networkMode":"PUBLIC"}' \
>   --environment-variables STRANDS_MOCK=1
> ```

---

## 5. CloudShell から呼び出して確認する

1. コンソール右上の **CloudShell** アイコンを開く（リージョンが手順 0 と同じことを確認） ※>_こんなやつです。
2. 以下を実行（`ARN` を手順 4 の値に置き換え）

```bash
# Runtime 名から ARN を自動で取得する（手入力するときは < > を付けないこと）
ARN=$(aws bedrock-agentcore-control list-agent-runtimes --region ap-northeast-1 \
  --query "agentRuntimes[?agentRuntimeName=='strands_workflow_sample'].agentRuntimeArn | [0]" --output text)
echo "$ARN"   # arn:aws:bedrock-agentcore:ap-northeast-1:123456789012:runtime/strands_workflow_sample-XXXXXXXXXX の形になっていること
SESSION="handson-session-$(date +%s)-0123456789abcdef"   # 33文字以上が必要

aws bedrock-agentcore invoke-agent-runtime \
  --region ap-northeast-1 \
  --agent-runtime-arn "$ARN" \
  --runtime-session-id "$SESSION" \
  --qualifier DEFAULT \
  --content-type application/json \
  --cli-binary-format raw-in-base64-out \
  --payload '{"prompt":"Rust製AIエージェントSDKの本番導入"}' \
  response.json

cat response.json
```

> **`AccessDeniedException ... bedrock-agentcore:InvokeAgentRuntime` が出たら**
> 1. エラーに出ている ARN に `<` `>` やプレースホルダーが残っていないか確認する（ARN が正しくないと権限チェックに一致しない）
> 2. ARN が正しいのに出る場合は、CloudShell を使っている IAM ユーザーに次の権限を付ける（管理者に依頼）
>
> ```json
> {
>   "Version": "2012-10-17",
>   "Statement": [{
>     "Effect": "Allow",
>     "Action": "bedrock-agentcore:InvokeAgentRuntime",
>     "Resource": "arn:aws:bedrock-agentcore:ap-northeast-1:<アカウントID>:runtime/strands_workflow_sample-*"
>   }]
> }
> ```

モックモードなら次のように返れば成功です。

```json
{"response":"(writer のモック応答)","status":"success"}
```

> コンソールの Runtime 詳細画面にテスト実行（Test / Playground）機能がある場合は、そこから同じ JSON を送っても構いません。

**ログの確認**: CloudWatch → ロググループ → `/aws/bedrock-agentcore/runtimes/<runtime-id>-DEFAULT`
起動時に `listening on 0.0.0.0:8080` が出ていればコンテナは正常に起動しています。

---

## 6. 本物のモデル（Bedrock）で動かす

### 6-1. モデルを使えるようにする

- デフォルトのモデルは **`jp.anthropic.claude-sonnet-4-6`**（日本の推論プロファイル）です。
  `jp.` の推論プロファイルは、リクエストを **東京（ap-northeast-1）と大阪（ap-northeast-3）にだけ** ルーティングするため、推論処理が日本国内で完結します。
  （`global.` は世界中のリージョンにルーティングされるため、本ハンズオンでは使いません）
- **Claude Sonnet 4.6 は Anthropic の初回利用フォーム（FTU）の提出が必要**です。
  Bedrock コンソール（東京リージョン）のモデルカタログ（Anthropic）からフォームを提出してください。
- フォームを出したくない場合は、フォーム不要の Claude Opus 4.7 の日本プロファイル `jp.anthropic.claude-opus-4-7` を、環境変数 `STRANDS_MODEL_ID` に設定して使えます。
  モデルを変えるときも、必ず **`jp.` で始まるID** を指定してください。

### 6-2. 実行ロールに Bedrock の権限を付ける

`jp.*` の推論プロファイル経由でモデルを呼ぶため、**東京の推論プロファイル** と、**東京・大阪のモデル** の両方を許可します。
条件（`bedrock:InferenceProfileArn`）により、モデルは `jp.` の推論プロファイル経由でしか呼べないようにしています。

1. **IAM** → **ロール** → 手順 4 で作成された実行ロール（`AmazonBedrockAgentCoreRuntimeDefaultServiceRole-...` など）を開く
2. **許可を追加** → **インラインポリシーを作成** → **JSON** に以下を貼り付け（`<アカウントID>` は `<` `>` ごと自分のアカウントIDに置き換え）

```json
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Sid": "InvokeJapanInferenceProfile",
      "Effect": "Allow",
      "Action": [
        "bedrock:InvokeModel",
        "bedrock:InvokeModelWithResponseStream"
      ],
      "Resource": "arn:aws:bedrock:ap-northeast-1:<アカウントID>:inference-profile/jp.*"
    },
    {
      "Sid": "InvokeModelsInJapanViaJpProfile",
      "Effect": "Allow",
      "Action": [
        "bedrock:InvokeModel",
        "bedrock:InvokeModelWithResponseStream"
      ],
      "Resource": [
        "arn:aws:bedrock:ap-northeast-1::foundation-model/*",
        "arn:aws:bedrock:ap-northeast-3::foundation-model/*"
      ],
      "Condition": {
        "StringLike": {
          "bedrock:InferenceProfileArn": "arn:aws:bedrock:ap-northeast-1:<アカウントID>:inference-profile/jp.*"
        }
      }
    }
  ]
}
```

> **補足**: 実行ロールを自動作成した場合、既定のポリシーに Bedrock の広い権限が含まれていることがあります。
> 日本国内に限定したい場合は、ロールの既定ポリシーに `bedrock:InvokeModel*` が含まれていないか確認し、含まれていれば外してください。
> モデルID を `jp.` にしている限り、推論は東京・大阪でのみ行われます（IAM はモデルIDの指定ミスを防ぐための追加の制限です）。

3. **次へ** → ポリシー名: `bedrock-invoke-strands-workflow-sample`（必須） → **ポリシーの作成**

### 6-3. モックをやめる

Bedrock AgentCore Runtime を エージェント>strands_workflow_sampleをクリックする。
**更新** ボタンをクリックして、高度な設定>環境変数 `STRANDS_MOCK` を削除し（必要なら `STRANDS_MODEL_ID` を追加）、保存します。
新しいバージョンが作られ、Ready になったら手順 5 のコマンドをもう一度実行します。今度はレポート本文が `response` に入って返ってきます（3 エージェントを順に呼ぶので 1〜2 分かかることがあります）。

---

## 7. コードを変更したときの更新手順

1. 手元で `./make-upload-zip.sh` を実行して zip を作り直す
2. S3 に **同じキーで上書きアップロード**
3. CodeBuild で **ビルドを開始** → ECR の `latest` が更新される
4. AgentCore Runtime を **編集（Update）** して同じイメージ URI のまま保存し、新しいバージョンを作る
   （Runtime はバージョン作成時のイメージを使うため、push しただけでは切り替わりません）
5. 手順 5 で確認

---

## 8. 後片付け

作成した順の逆に削除します。

1. **AgentCore Runtime**: `strands_workflow_sample` を削除
2. **ECR**: リポジトリ `strands-workflow-sample` を削除（イメージごと）
3. **CodeBuild**: プロジェクト `strands-workflow-sample-build` を削除
4. **S3**: バケットを空にしてから削除
5. **IAM**: CodeBuild のサービスロールと AgentCore の実行ロールを削除
6. **CloudWatch Logs**: `/aws/codebuild/strands-workflow-sample-build` と `/aws/bedrock-agentcore/runtimes/...` のロググループを削除
