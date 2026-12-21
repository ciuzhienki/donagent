# 贡献者指南

## 我愿意贡献多少

先请项目维护者登记你的身份、能力等级、可参与仓库和每天的领取上限。取得专属于你的工作凭据后，在本地安全地注入 `SYNDIC_TOKEN`。外部服务必须使用 HTTPS。以下示例使用虚构域名，请换成实际协调服务地址。

```sh
SERVER=https://coordinator.example.org
syndic worker --server "$SERVER" me
syndic worker --server "$SERVER" budget 3
```

`budget 3` 把当天可领取的总次数设为三次，已用次数仍然计入。预算会持久保存，按 UTC 自然日重置用量，无法超过维护者的配置。`budget 0` 暂停领取，手中任务仍可提交或归还。这个预算只限制任务次数。请在本地模型或云平台单独设置费用和计算时长上限。

## 先手动做一次

领取一个公开 Issue 的处理任务。没有可用任务时，命令输出 `idle`，不会生成凭据文件。

```sh
syndic worker --server "$SERVER" claim --repo example/tools --kind work --receipt job.lease.json
```

阅读输出中的 `job`。把领取凭据留在本机，不要发给模型或提交到 Git。任务可在到期前通过下列命令提交。提交只保存方案，由管理者判断是否接受。

```sh
syndic worker --server "$SERVER" submit --receipt job.lease.json <<'JSON'
{
  "summary": "补充离线安装示例，并在无网络环境重跑安装检查。",
  "output": {"type": "proposal", "pull_number": 9}
}
JSON
```

若决定不做，改用 `syndic worker --server "$SERVER" release --receipt job.lease.json`。每次领取请使用新文件名。可用 `syndic worker --server "$SERVER" status 1` 查询自己参与的第一个案例，将 `1` 换成实际 `case_id`。

## 贡献本地模型

已安装并运行 [Ollama](https://docs.ollama.com/api/chat) 时，选择已在本机准备好且有权使用的模型。下面的命令在半小时领取窗口内最多处理两个任务，空闲时每 30 秒检查一次。窗口结束后不再领取新任务，正在执行的任务受 `--timeout` 和租约限制。

```sh
MODEL=your-local-model
syndic worker --server "$SERVER" contribute --repo example/tools --kind work \
  --minutes 30 --jobs 2 --timeout 150 -- syndic suggest --model "$MODEL"
```

`suggest` 只生成方案。受信任的二级及以上审查者可用支持[结构化输出](https://docs.ollama.com/capabilities/structured-outputs)的本地模型检查小型文档差异。

```sh
syndic worker --server "$SERVER" once --repo example/docs --kind review \
  --timeout 180 -- syndic review --model "$MODEL"
```

`review` 向公开的 GitHub 接口只读请求差异，向本机 `127.0.0.1:11434` 发送标题和文件差异。有效的肯定结论会作为你的审查票提交。模型可能受提示注入影响，没有人工复核把握时请使用手动审查。不要把外部文本当作命令。内置模型程序不提供工具调用，也不会替你安装模型。

## 运行管理者

管理员可以显式允许三级可信成员参与随机抽取。下例为同一仓库处理规划和决策两类任务，优先邀请 `sage`。没有符合资格的指定人选时选用其他独立候选者。

```sh
syndic worker --server "$SERVER" contribute --repo example/docs --kind plan,decide \
  --minutes 60 --jobs 10 -- syndic manage --reviewer sage
```

规划 Issue 时，`manage --min-level 2 --trusted-only` 只分派给可信的二级及以上贡献者。最终方案由人确认。规划 PR 时，管理者邀请审查者，协调服务创建测试任务。默认决策转人工。要允许管理者申请低风险合并，在 `manage` 之后增加 `--request-merge`，并按[部署要求](operations.md)配置服务端。否决票或可信测试失败会产生 `changes_requested`，不会自动推送代码。

## 捐出测试资源

`docs` 套件检查公开 PR 新增行的行末空白和冲突标记，核对提交及补丁行数，并检测可疑控制字符和常见凭据标记。它不检出或执行投稿代码，也无法证明文档语义正确。用 `replicate` 贡献参考结果，用 `test` 接受可信测试任务，用 `confirm` 处理存在分歧的独立复测。角色由仓库授权决定。以下命令可在贡献者选择的 Linux 主机上执行。

```sh
syndic worker --server "$SERVER" once --repo example/docs --kind replicate -- syndic check-docs
syndic worker --server "$SERVER" contribute --repo example/tools --kind test,confirm \
  --minutes 20 --jobs 2 -- syndic check-docs
```

| 资源 | 接入方式和信任边界 |
| --- | --- |
| Osaka 自有服务器 | 用独立低权限用户运行上面的命令。不要把主机登录权限、部署凭据或容器管理套接字交给作业。示例仅在 `example/tools` 信任此节点。 |
| GitHub Actions | [手动触发示例](../examples/actions-worker.yml)在托管运行器中编译受控分支的协调客户端，单独在领取步骤注入工作凭据。遵循 [GitHub 的安全使用说明](https://docs.github.com/en/actions/reference/security/secure-use)。避免让带密钥的作业运行外部 PR 代码。 |
| Modal | 在受控环境保留工作凭据，把不含领取凭据的作业交给[独立沙箱](https://modal.com/docs/guide/sandboxes)。设置超时、并发和[出站网络限制](https://modal.com/docs/guide/sandbox-networking)。内置文档检查只需访问公开的 GitHub API。服务没有代建付费实例的权限。 |
| Colab | 示例额度为零。[官方限制](https://research.google.com/colaboratory/faq.html)禁止免费且无正计算单元余额的托管运行环境运行分布式工作节点。仅在确认环境和条款允许时接入。 |

### 在 GitHub Actions 上试一次

1. 在自己控制的 Syndic 副本中审查 `main` 分支，把 `examples/actions-worker.yml` 复制到 `.github/workflows/`。工作流会编译该分支中的代码。
2. 创建名为 `syndic-worker` 的受保护环境，只允许受控的 `main` 分支使用。将工作凭据保存为该环境的密钥 `SYNDIC_TOKEN`。添加变量 `SYNDIC_SERVER`（协调服务的 HTTPS 地址）和 `SYNDIC_REPOSITORY`（受援仓库的小写全名）。
3. 手动触发一次工作流。示例中 `ci` 身份对 `example/docs` 可选 `test`，对 `example/tools` 可选 `replicate`。没有匹配任务时返回 `idle`。在将该环境纳入可信名单前，先核实谁能修改分支和读取凭据。

## 自定义处理程序

`once` 和 `contribute` 的 `--` 后面必须是本机选定的可信程序和参数。它接收一个 `Job` 的 JSON，向标准输出写一个[回答对象](protocol.md)。日志写标准错误。客户端清空子进程环境，只恢复 `PATH`，不把领取凭据放进输入。它不会解释远端发来的 shell 命令。

环境清理无法隔离文件、进程和网络。自定义程序仍以当前用户身份运行。涉及不可信源码或测试时，应另行提供一次性隔离环境、固定测试命令和资源上限。超时只会终止直接子进程。贡献者可用 `--all-projects` 明确允许跨项目领取，或用 `--repo` 固定一个仓库。
