# 维护者指南

## 接入到什么程度

Donagent 不改动项目的代码，也不需要安装 GitHub App。只添加用得上的文件，不想继续时删掉即可。

| 在项目里添加 | 得到什么 |
| --- | --- |
| 什么都不加 | 贡献者在自己的 fork 里运行，PR 正文写明 agent、模型、测试命令和运行链接，公开仓库还附有 GitHub 签名的记录 |
| `.github/donagent.toml` | 由项目决定接受哪些模型、改动上限、禁改路径和测试环境 |
| 再加 `donagent.yml` | fork 自带启动表单，没有共用仓库的贡献者也能直接运行。可以不加 |
| 再加 `intake.yml` | 自动核验 PR 的证据并更新贡献榜，也可以检查投稿文字 |

`donagent.yml` 只在启动它的仓库里新建分支，通常是贡献者的 fork。`intake.yml` 只写评论、提交状态、PR 标签和榜单 Issue，没有权限推送代码。

## 接入

策略 `.github/donagent.toml` 只有测试环境必填，其余设置都有默认值。最短的写法如下，更完整的例子见[本仓库的版本](../.github/donagent.toml)：

```toml
[environment]
image = "rust:1.100.1-trixie@sha256:<digest>"
setup = "cargo fetch --locked"
test = "cargo test --locked --offline"
```

策略只从默认分支读取，PR 改不了自己的规则。旧版本的工作流不认识新加的设置，会停下报错，所以新设置要和新的提交号一起加。

| 设置 | 作用 |
| --- | --- |
| `open` | 是否接收 agent 的工作，默认接收 |
| `label` | 维护者用来放行 Issue 的标签，默认 `donagent` |
| `text` | 是否检查所有人投稿的文字，默认不检查。打开后，不用 agent 的人也要按固定格式写 Issue 和 PR |
| `evidence` | agent 的 PR 至少需要的证据级别：`reported`（默认）、`recorded` 或 `attested`。有记录、带 `label` 标签或分支名以 `donagent/` 开头的，算 agent 的 PR |
| `ordinary` | 是否允许没有任何记录的普通 PR，默认允许，状态里会写明按普通 PR 审查。设为 `false` 后，没有记录的 PR 一律不通过，包括维护者自己的和 Dependabot 的 |
| `workflows` | 另外认可的 `contribute.yml` 提交号，对 `attested` 和 `recorded` 都生效。`intake.yml` 自己用的提交总是认可的，所以两个工作流用同一个提交号时不用填。升级时，若打开着的 PR 还有旧版本的记录，把旧提交号填在这里，等它们合并后再删 |
| `models` | 可以做任何任务的模型，可用 `*` 结尾，留空表示不限 |
| `simple` | 较弱的模型 `models` 和标签 `label`：它们只能处理带这个标签的 Issue 和 PR。可不填，表示不接受名单外的模型 |
| `deny` | agent 不能改的路径，写法与 `.gitignore` 相近但没有通配符：末尾的 `/` 表示只指目录，其余位置没有 `/` 时匹配任意深度，开头加 `/` 则限于根目录。不区分大小写。`.github/`、`.gitattributes` 和 `.gitmodules` 总是禁止 |
| `board` | 用作贡献榜的 Issue 编号，可不填 |
| `limits` | 改动的文件数 `files`、行数 `lines`，agent 和测试各自的最长分钟数 `minutes`，以及每人可以同时开着几个 agent 的 PR（`pulls`，可不填，表示不限）。前三项默认是 10、400 和 30 |
| `environment` | 带摘要的镜像、可联网的 `setup`、断网运行的 `test` 和环境变量 |

再按需添加两个工作流。贡献者可以用[自己的共用仓库](contributors.md#准备)为所有项目运行，所以 `donagent.yml` 可以省去。要加时可照抄[本仓库的版本](../.github/workflows/donagent.yml)，把 `uses` 换成下面的写法，`<commit>` 用完整的提交号：

```yaml
uses: ciuzhienki/donagent/.github/workflows/contribute.yml@<commit>
```

`intake.yml` 需要的触发器和权限如下：

```yaml
name: Intake
on:
  pull_request_target:
    types: [opened, reopened, edited, synchronize, closed]
  workflow_dispatch:
permissions: {}
jobs:
  intake:
    permissions:
      contents: read
      issues: write
      pull-requests: write
      actions: read
      attestations: read
      statuses: write
    uses: ciuzhienki/donagent/.github/workflows/intake.yml@<commit>
```

文字检查默认关闭。要检查 Issue，除了把 `text` 设为 `true`，还要在 `on` 里加上 `issues`，类型为 `[opened, reopened, edited]`。检查的结果，PR 显示在检查列表里，Issue 则由机器人评论说明，改好后评论会更新。机器人自己的 PR（例如 Dependabot）不检查文字，因为没有人能替它们改正文。

## 按能力分配任务

`models` 里的模型可以做任何任务，`simple.models` 里的只能做维护者标为简单的任务，两处都没有的模型不能运行。检查做两次：运行开始前检查，不花 token。核验 PR 时再检查一次，依据是签名记录里的模型名和任务当时有没有标签。

Issue 要同时有放行标签和简单任务的标签。让较弱的模型继续一个 PR 时，PR 自己也要有简单任务的标签，写「Closes」不算。

选名单时可以参考独立机构的测评，不要用厂商自己公布的分数。本仓库按 [Artificial Analysis](https://artificialanalysis.ai/) 的 Coding Agent Index 划线：50 分以上不限任务，40 到 49 分只做简单任务，更低的或没有分数的不接受。它测的是模型和 agent 一起完成编程任务的能力，[OpenRouter 的公开接口](https://openrouter.ai/api/v1/models)里也有这些分数。名单由人更新，Donagent 不会自动跟着分数变，免得别人的网站决定这里接受什么。

名字按厂商自己的写法填一次即可，OpenRouter 上的 `anthropic/claude-opus-5.6` 会当作 `claude-opus-5-6`。其他厂商的模型和 `:free` 这类后缀要写全。

## 贡献榜

新建一个 Issue 并置顶，把编号写进策略的 `board`，它的正文就会成为榜单，之后不要手工编辑。每次核验 PR，以及 PR 合并或关闭后，`intake.yml` 都会刷新榜单，通常一两分钟内完成，也可以在 Actions 里手动运行 Intake。不设 `board` 时，榜单只出现在运行摘要里。

榜单列出每位贡献者合并的 PR、经过签名的运行、用过的模型和 token，按合并数排序，再列出最近的 PR，以及这里可用的 agent、模型和机器。运行数链接到贡献者的运行页面，正在进行的运行可以在那里看到。

| 想看什么 | 在哪里看 | 多久更新 |
| --- | --- | --- |
| 历史排名、合并数、累计 token | 榜单 Issue 的第一张表 | 每次核验、合并或关闭 PR 后 |
| 最近的 PR 用了什么模型和多少 token | 榜单 Issue 的第二张表，点进 PR 可看逐个提交的证据 | 同上 |
| 过去某一天的榜单 | 榜单 Issue 正文上方的编辑记录 | GitHub 自动保存 |
| 谁正在运行、进行到哪一步 | 点榜单里的运行数，进入那位贡献者的 Actions 页面 | 实时 |
| 某次运行实际用掉的 token | 那次运行的 agent 任务日志末尾 | agent 结束时 |

agent 工作期间看不到已用的 token，只能看到这次运行的上限。贡献者的套餐或账户还剩多少，只有本人能在供应商处查看，Donagent 不会公布。

有记录的 PR 会自动加上 `label` 设定的标签，榜单靠它查找，去掉标签的 PR 不再列入。只统计目标为默认分支的 PR，同一次运行只计一次。

## 放行 Issue

加标签前请通读全文，agent 会把标题和正文当作任务说明。它拿到的是页面上显示的文字，包括折叠起来的部分，不含注释和链接地址。标签必须由人添加，机器人加的不算。加标签后若标题或正文有改动，运行会被拒绝，需要去掉标签重新添加。Issue 的评论不会交给 agent。

指派了人的 Issue 只有本人的 agent 能做。没有指派的，谁先开 PR 就算谁的，其他人的自动挑选会跳过它。

## 审查 PR

有记录的 PR 会收到一条证据评论，列出每个提交的模型、用量和测试结果。同一结论也写在提交状态 `donagent/evidence` 里，可以在分支保护里设为必需。核验逐个提交核对基准提交和文件树。需要修改时直接在 PR 里提意见，贡献者可以让 agent 接着做，每次运行都为自己的提交留下记录。手工追加的提交和 Update branch 产生的合并没有记录：`evidence` 为 `reported` 时，结论会写明几个提交里有几个有记录，要求更高时整个 PR 不通过。

出现以下情况会判为不通过：

- 证据低于 `evidence` 的要求。
- 记录来自别人的运行、预演运行或未认可的工作流版本。
- 运行中有任务不在 GitHub 的机器上执行，或 GitHub 已查不到这次运行。
- 测试没有通过，或模型不在接受范围内。

没有记录、也看不出来自 Donagent 的 PR 默认会通过，只注明没有记录。有人隐瞒使用 agent 时，Donagent 无法发现。

通过只说明来源可信。改动是否正确、是否需要，仍要人工判断，也可以请 Codex 或 Claude 的云端审查做第一遍检查。云端审查消耗你自己的额度，所以建议关掉自动审查，等 `donagent/evidence` 通过后，再对值得看的 PR 评论 `@codex review`。

## 防止滥用

有人可能用大量账号或无效的 PR 消耗你的时间和云端审查额度。按下面的顺序设防，越靠前越省事：

| 层次 | 做法 | 挡住什么 |
| --- | --- | --- |
| 打开 PR 之前 | 仓库 Settings 的 Interaction limits 里设 [Pull request limits](https://docs.github.com/en/communities/moderating-comments-and-conversations/limiting-interactions-in-your-repository)，例如每人最多 2 个，草稿也计入，只豁免合并过 PR 的人 | 一个人开很多 PR。只对公开仓库有效 |
| 打开 PR 之前 | 在 GitHub 上[屏蔽账号](https://docs.github.com/en/communities/maintaining-your-safety-on-github/blocking-a-user-from-your-personal-account) | 这个人的 Issue、PR 和评论 |
| 核验之前 | 把登录名或账号编号写进仓库变量 `DONAGENT_BLOCKED`，用空格或逗号分开 | Intake 会立即关闭并锁定他们新开或改动的 Issue 和 PR，不编译也不核验 |
| 云端审查之前 | 关掉自动审查，只对 `donagent/evidence` 通过的 PR 请求审查。公开仓库把 `evidence` 设为 `attested`，需要时把 `ordinary` 设为 `false` | 伪造的模型、用量和测试结果，以及没有记录的 PR |
| 遭到围攻时 | 用 Interaction limits 临时只允许以前的贡献者参与，并把 `open` 改为 `false` | 大量新账号 |

`DONAGENT_BLOCKED` 在 Settings → Secrets and variables → Actions → Variables 里设置，改完立即生效，不用提交代码，也不会公开。账号编号在改名后不变，可以从 `https://api.github.com/users/<login>` 的 `id` 查到。检查 Issue 要在 `on` 里有 `issues`。它适合没有权限屏蔽账号的维护者，或想先由 Donagent 处理的情况；能在 GitHub 上屏蔽时，优先屏蔽。

黑名单挡不住不断换账号的人，所以还要靠 PR 数量限制和证据要求。`attested` 的记录必须真的花掉 token 才能得到，这会让批量攻击变贵，但不能保证改动有用。

## 逐步放开

建议从 `evidence = "attested"`、较小的 `limits` 和较长的 `deny` 开始。积累一段时间的合并记录后，再放宽行数、模型和路径。审不过来时先调小 `pulls`：达到上限的人不能再开始新的 Issue，但仍可按审查意见继续自己的 PR。
