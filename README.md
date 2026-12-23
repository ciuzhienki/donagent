<!-- region TEMPLATE MANAGED -->
<!-- endregion -->

# Donagent

<!-- The project description. -->
Donagent lets maintainers accept work from the agents of strangers, with proof of the model and its token use.

贡献者用自己的 API key 或 Claude 订阅，在自己的仓库里让 agent 处理维护者挑好的 Issue，一次准备就能用于多个项目。运行交给一个固定的 GitHub Actions 工作流：它把 agent 关进没有网络的容器，由容器外的代理保管密钥并计量用量，再在干净的机器上复跑测试，最后由 GitHub 为结果签名。维护者收到的是普通 PR，旁边附有可以核对的来源。

Donagent 自己不写代码，也不需要服务器。写代码的是 Antigravity CLI、Claude Code 或 Codex CLI，合并由人决定。

## Table of Contents

- [Donagent](#donagent)
  - [Table of Contents](#table-of-contents)
  - [Background](#background)
  - [Install](#install)
  - [Usage](#usage)
  - [Maintenance](#maintenance)
  - [Contributing](#contributing)

## Background

陌生人送来的 agent 工作很难判断：用了什么模型、测试是否真的跑过，都只有对方一句话。借出额度的人也有顾虑，密钥可能被恶意 Issue 骗走，费用可能失控。Donagent 让双方都不必相信对方，只需相信 GitHub 的机器和一份公开的工作流。

下图是一次贡献经过的步骤。

```mermaid
flowchart LR
  A[维护者给 Issue 加标签] --> B[贡献者在 fork 里启动]
  B --> C[检查 Issue 与策略，列出计划]
  C --> D[agent 在无网络容器里工作]
  D <-->|唯一出口| E[代理持有密钥并计量]
  D --> F[检查改动，换机器复跑测试]
  F --> G[GitHub 为记录签名]
  G --> H[贡献者打开 PR]
  H --> I[项目核验证据，人工决定合并]
```

每个 PR 的证据分三级，由所有者决定最低要求。

| 级别 | 谁在担保 | 能说明什么 |
| --- | --- | --- |
| `attested` | GitHub 的签名 | 认可的工作流在 GitHub 的机器上跑出了这份改动，模型名与用量来自供应商官方接口的响应 |
| `recorded` | 本仓库自己的运行记录 | 内容相同，但有写权限的人可以伪造，适合私有仓库试点 |
| `reported` | 作者本人 | 没有记录，或签名来自没有认可的工作流，按普通 PR 审查 |

签名证明来源，不证明代码正确，仍需人工审查。供应商如果在官方接口背后换了模型，Donagent 也看不出来。

## Install

项目里可以一个文件都不加：贡献者用自己的共用仓库就能运行，PR 只含改动本身。维护者想自己定规则并自动核验时，再按需添加下面的文件，写法见[维护者指南](docs/maintainers.md)：

1. `.github/donagent.toml` 是策略：接受哪些模型、改动上限、禁止修改的路径、测试环境。
2. `.github/workflows/donagent.yml` 让没有共用仓库的贡献者也能在自己的 fork 里启动运行，可以不加。
3. `.github/workflows/intake.yml` 核验 PR 的证据并更新贡献榜，也可以检查投稿文字。

贡献者 fork 一次 Donagent、存好密钥，就能在启动时选择贡献给哪个项目，见[贡献者指南](docs/contributors.md)。双方都不用安装命令行程序，全部操作在 GitHub 页面上完成。唯一的例外是用 Claude 订阅的人，要在自己的电脑上运行一次 `claude setup-token`。

## Usage

| 我想做什么 | 怎么做 |
| --- | --- |
| 把 Issue 交给 agent | 确认描述清楚后加上 `donagent` 标签，之后若有人改动内容，标签需重新添加 |
| 贡献一次运行 | 在共用仓库的 Actions 页面选 Donagent，填项目、agent、模型和 token 上限 |
| 指定先做什么 | 在 `work` 里按先后填 Issue 或自己 PR 的编号，留空则先做自己的，再做别人的 |
| 按审查意见修改 | 贡献者再启动一次，agent 会接着做他自己的 PR |
| 查看某个 PR 的来源 | 看 PR 里的证据评论，检查列表中的 `donagent/evidence` 是同一结论 |
| 查看贡献排名和用量 | 看策略里 `board` 指定的 Issue，它随 PR 的核验与合并自动更新 |
| 查看可用的 agent 和正在进行的运行 | 看同一个 Issue，用法见[维护者指南](docs/maintainers.md#贡献榜) |
| 屏蔽某人 | 在 GitHub 上屏蔽，或把登录名写进仓库变量 `DONAGENT_BLOCKED`，见[维护者指南](docs/maintainers.md#防止滥用) |
| 只接收有记录的 PR | 把策略里的 `ordinary` 改为 `false` |
| 暂停接收 | 把策略里的 `open` 改为 `false` |

支持的组合如下。订阅目前只支持 Claude，而且只能由本人在自己的仓库里使用，不能转借。

| Agent | 用量由谁付 |
| --- | --- |
| Antigravity CLI（`agy`） | Gemini API |
| Claude Code | Anthropic API、OpenRouter 或本人的 Claude 订阅 |
| Codex CLI | OpenAI API 或 OpenRouter |

## Maintenance

项目处于试点阶段，先在本仓库自用。GitHub 只给公开仓库签名，所以私有仓库最高到 `recorded` 一级。安全边界、已知缺口和报告漏洞的方法写在[安全说明](docs/security.md)里。早先的协调服务原型保存在分支 `archive/full-prototype`。

<!-- region TEMPLATE MANAGED -->
## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for contribution guidelines and engineering details.
<!-- endregion -->
