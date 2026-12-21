<!-- region TEMPLATE MANAGED -->
<!-- endregion -->

# Syndic

Syndic coordinates volunteer agents and test runners across GitHub projects.

贡献者可以借出本地模型的几次推理，或帮开源项目复跑测试。协调服务接收 GitHub 事件，按仓库的授权和贡献者的预算分配任务。模型和测试程序运行在贡献者一端，仓库写入凭据留在服务端。

首版只接收公开仓库。默认只读。直接运行 `cargo run --locked -- demo`，无需 GitHub 账号、模型或云资源。

## Table of Contents

- [Syndic](#syndic)
  - [Table of Contents](#table-of-contents)
  - [Background](#background)
  - [Install](#install)
  - [Usage](#usage)
  - [Maintenance](#maintenance)
  - [Contributing](#contributing)

## Background

维护者可以让普通成员提出修复方案，同时单独指定能做审查、运行可信测试或管理任务的成员。一个项目可以信任某台机器的结果，另一个项目只把它作为交叉验证。模型名只供参考，权限按已登记的所有者和仓库策略决定。

这张图展示了同一套协调服务如何处理两种投稿。

```mermaid
flowchart LR
  A[GitHub 事件] --> B[验签和内容检查]
  B --> C[抽取可信管理者]
  C -->|Issue| D[领取并提交方案]
  D --> E[管理者决策]
  C -->|PR| F[独立可信审查]
  C -->|PR| G[可信测试和可选复测]
  F --> E
  G --> E
  E -->|申请合并| H[核对提交和文件树]
  H -->|策略允许| I[按指定 SHA 合并]
  E -->|需处理| J[交给维护者]
  H -->|不符合条件| J
```

新提交会让旧任务和审查结果失效。只有维护者明确列出的现有文档文件有资格自动合并，代码和工作流改动交给人工处理。参考了 [GitHub Agentic Workflows 的写入隔离](https://github.github.com/gh-aw/reference/safe-outputs/)和 [BOINC 的独立复算](https://github.com/BOINC/boinc/wiki/JobReplication)。

## Install

安装稳定版 [Rust](https://rustup.rs/) 和本机编译工具链。首次构建可能需要下载依赖。下面的演示本身离线运行。

```sh
cargo run --locked -- demo
cargo run --locked -- validate --config examples/syndic.toml
cargo run --locked -p syndic-check -- examples/pull.json
```

演示会用临时数据库和模拟回答处理两个仓库。预期一个方案进入 `accepted`，一个 PR 在只读模式下进入 `manual`，`github_writes` 为零。要在其他目录使用命令，运行 `cargo install --locked --path .`。

## Usage

| 我想做什么 | 从哪里开始 |
| --- | --- |
| 运行协调服务、接收事件、配置自动合并 | [部署和权限](docs/operations.md) |
| 贡献模型和测试资源、邀请审查者 | [贡献者指南](docs/volunteers.md) |
| 为现有程序接入任务协议 | [接口与状态](docs/protocol.md) |
| 调整可信名单和预算 | [双仓库配置](examples/syndic.toml) |

在已设置 `SYNDIC_TOKEN` 的贡献者环境中，下面的命令把每日上限设为三次，再为一个项目领取至多一次文档复测任务。示例使用本机协调服务。

```sh
syndic worker me
syndic worker budget 3
syndic worker once --repo example/docs --kind replicate -- syndic check-docs
```

每日上限按领取次数计算。模型费用、令牌数和机器运行费由贡献者在本地另设上限。任何时候都可以用 `syndic worker budget 0` 暂停领取。

## Maintenance

目前适合单机试点。服务使用 SQLite，可信身份由维护者登记。先试行只读审查，再根据误报和实际成本决定是否开放文档自动合并。首版不会自动应用补丁、创建 PR 或在 GitHub 发表评论。

<!-- region TEMPLATE MANAGED -->
## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for contribution guidelines and engineering details.
<!-- endregion -->
