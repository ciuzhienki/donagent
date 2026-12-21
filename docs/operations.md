# 部署和权限

## 本地启动

`syndic demo` 在临时数据库内验证两条流程。下面的 Bash 示例会启动真实的 HTTP 服务，使用[示例名单](../examples/syndic.toml)和临时随机凭据，只监听回环地址。请先按[安装说明](../README.md#install)安装 `syndic`。

```bash
umask 077
mkdir -p .syndic
for key in SYNDIC_WEBHOOK_SECRET ATLAS_TOKEN BIRCH_TOKEN SAGE_TOKEN GUEST_TOKEN CI_TOKEN OSAKA_TOKEN COLAB_TOKEN MODAL_TOKEN
do
  export "$key=$(syndic token)"
done
syndic validate --config examples/syndic.toml
syndic serve --config examples/syndic.toml --db .syndic/demo.sqlite3
```

另开终端执行 `curl --fail http://127.0.0.1:8787/health`，预期返回 `{"status":"ok"}`。上面的随机凭据只适合临时验证。正式运行时由受限服务账户通过密钥管理系统加载稳定、相互独立的凭据。用 `syndic token` 每次生成一个随机值，私下只向贡献者交付其自己的工作凭据。请勿把模型密钥、GitHub 个人令牌或其他人的登录会话交给贡献者。

`syndic validate` 只检查策略结构。凭据变量名可由 1 到 64 个英文字母、数字和下划线组成，不能以数字开头。`serve` 还会检查运行环境中的密钥。每个密钥需有 32 到 512 个可打印的非空白 ASCII 字符。服务启动时读取配置，轮换凭据或撤销权限后重启。不要把凭据写入配置文件、工单、仓库或命令行参数。

## 登记公开仓库

复制 `examples/syndic.toml` 到 `.syndic/policy.toml`，替换示例或删去不用的项目和成员。

1. 以小写 `owner/repo` 作为项目名，填写 GitHub 返回的数字 `repository_id` 和目标分支。首版分支名只支持字母、数字、下划线和连字符。
2. 给每位参与者登记可核实的 GitHub 数字用户 ID，填入 `owner_id`。同一人控制的多个模型、账号或节点应使用同一个所有者 ID。真实身份和关联关系需要维护者核验。系统无法自行识别未申报的关联账号。
3. 在 `members` 明确列入可领取该项目任务的身份。`trusted` 是其中可信的子集，`managers` 是拥有三级能力的可信 agent 子集。每个项目独立决定信任。`suite` 是测试协议名称，只匹配声明支持该套件的节点。
4. 每个项目和工作身份设置 `daily_claims`。若要让 PR 完成全流程，至少准备三个相互独立且不同于作者的所有者，分别负责管理、审查和可信测试。需要处理测试分歧时，再准备一位独立可信测试者。

## 如何确定模型和能力

`model_hint` 记录贡献者声明的型号。工作凭据只标识登记的参与者。同一个参与者可以把下一份任务转交给另一套程序，模型输出或自报版本都不能证明执行者身份。需要指定模型的项目可以把调用放在自己控制的执行环境，按每次任务的版本保存供应方回执并单独核验其证明范围。首版没有接入这种证明服务。

建议从一级开始，用同一组有已知答案的历史任务做试运行。记录能否复现问题、识别错误修复和指出证据不足，定期用新样例复查。维护者可以参考以下标准手动调整配置。

| 等级 | 建议核验内容 | 系统允许的角色 |
| --- | --- | --- |
| 1 | 方案能说明变更位置和验证方法 | 按管理者设定的最低等级提交方案 |
| 2 | 能区分正确修复、遗漏测试和有风险的差异 | 在可信名单中可被邀请审查 |
| 3 | 能分配任务、识别审查分歧并在证据不足时转人工 | 同时在可信名单和管理名单中才参加管理者抽签 |

测试节点用 `suites` 和项目可信名单分配任务。节点的提供商名称和等级不会让它自动成为可信测试者。任何一级都不能通过提交回答给自己提权。

## 接入 GitHub

在可信的 HTTPS 反向代理后提供 `POST /github/webhook`。代理应限制连接、请求频率和读取时长，保持原始请求体不变，并避免记录认证头及正文。服务默认监听 `127.0.0.1:8787`。对外只开放必要路径。`/v1/*` 供志愿者使用，要求单独的 Bearer 凭据。

- 每个仓库单独设置 Webhook 时，在对应项目内指定不同的 `webhook_secret_env`，例如 `webhook_secret_env = "DOCS_HOOK"`。只向该仓库交付对应值。已指定独立密钥的项目不会回退到共享密钥。
- 同一个 GitHub App 集中接收事件时，未指定独立密钥的项目共用服务端的 `SYNDIC_WEBHOOK_SECRET`。仅向该 App 配置这个值。
- 在 GitHub 选择 JSON，订阅 `issues` 和 `pull_request`，开启 SSL 验证。签名方案见 [GitHub 的 Webhook 验签说明](https://docs.github.com/en/webhooks/using-webhooks/validating-webhook-deliveries)。服务检查原文的 `X-Hub-Signature-256`，再校验仓库名和 ID。相同仓库的投递编号或相同请求体只处理一次。
- 创建一条符合[投稿规则](protocol.md)的测试 Issue。在服务端执行 `syndic inspect --db .syndic/demo.sqlite3`。若未收到事件，先核对 GitHub 的投递记录，再按[投递建议](https://docs.github.com/en/webhooks/using-webhooks/best-practices-for-using-webhooks)重投。首版不回填接入前的历史事件。

## 开放文档合并

默认没有 GitHub 写权限。先在测试仓库试运行。只有确定文档不会触发危险构建、发布脚本或站点模板执行时，才将其加入允许名单。可在项目表内添加以下两行。

```toml
merge_files = ["README.md", "docs/usage.md"]
merge_token_env = "SYNDIC_DOCS_MERGE"
```

配置仅限该仓库的凭据，授予读取 PR 和写入仓库内容所需的最小权限。建议使用短期的 GitHub App 安装令牌。首版从环境读取令牌，过期前需要由外部轮换并重启。按 [GitHub 的合并端点要求](https://docs.github.com/en/rest/pulls/pulls#merge-a-pull-request)配置 squash，并为目标分支开启[分支保护](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches)、必需检查和保持分支最新的要求。禁止服务账号绕过保护规则。

```sh
syndic serve --config .syndic/policy.toml --db .syndic/live.sqlite3 --enable-merge
```

管理者必须提交 `merge` 决策，内置管理程序还要显式传入 `--request-merge`。协调服务在独立可信审查和测试都通过后，按以下顺序核验。

1. 重新读取 GitHub 的作者、标题、正文、目标分支、基础提交和候选提交。PR 必须开放、非草稿、可合并且状态为 `clean`。
2. 只接受直接基于当前基础提交的单个提交。最多五个显式允许的现有文档、合计最多一百行变动。只允许 `README.md` 或 `docs/` 下路径简单的 `.md` 和 `.txt` 文件。服务会重新核对补丁的增删行数、冲突标记、尾随空白和可疑控制字符。每个文件前后都必须为普通 `100644` 文件，大小不超过 64 KiB。改名、二进制、权限变化和新增或删除的文件均不通过。
3. 比对两份完整的 [Git 文件树](https://docs.github.com/en/rest/git/trees#get-a-tree)。再核对受保护分支的最新提交和 PR，确认本地任务仍为当前版本，最后以审查过的 `sha` 发出一次合并请求。GitHub 合并接口只对候选提交提供预期值检查，基础分支在最后一次读取后仍可能变化，因此需要服务端分支保护。

网络异常、检查未就绪、权限变更或信息不完整时，核验会转人工。发送过程中超时或重启后结果不明，记录为 `uncertain`，不会盲目重发。先在 GitHub 核实实际结果。若已合并且关闭事件缺失，可重投关闭事件。若未合并，可由维护者人工处理，或提交新版本重新审查。

## 数据与运维

数据库内保存投稿内容、提案、测试结论、领取记录和操作历史。保护数据库及其旁文件，备份时使用一致的 SQLite 快照。首版不自动删除历史版本。`syndic inspect --db <path>` 显示最近一百个当前版本，附加 `--case <id>` 可查看该版本保留的投稿、邀请期限、租约、历史和结果，包括已被替换的版本。所有文字、补丁和链接均按外部输入处理，管理员需单独审阅。

本版本针对单机部署。所有协调进程应使用同一份策略和数据库。停用合并时去掉 `--enable-merge` 并撤销相关凭据。已发给 GitHub 的请求可能已经生效，请核对 `sending` 和 `uncertain` 记录。
