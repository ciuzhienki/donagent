<!-- region TEMPLATE MANAGED -->

# Contributing

Follow the style guides in [`docs/style/`](docs/style/).
<!-- endregion -->

新增功能前请先说明希望解决的维护问题。修正缺陷可以直接提交 PR，说明改动和复现结果。请勿在公开投稿中粘贴凭据、私人日志或未公开的安全问题。

## Table of Contents

- [Contributing](#contributing)
  - [Table of Contents](#table-of-contents)
  - [Architecture](#architecture)
  - [Development Setup](#development-setup)
  - [Workflow](#workflow)
  - [Decisions](#decisions)

## Architecture

- `crates/check` 负责文本规则和独立的 `syndic-check` 命令。服务与工作流共用该库。
- `src/server.rs` 和 `src/intake.rs` 处理认证、事件和输入边界。`src/config.rs` 解析本地策略。
- `src/case.rs` 和 `src/case/transition.rs` 决定谁可以领取、提交和批准任务。`src/store` 用 SQLite 事务保存版本、配额、租约和合并阶段。
- `src/github.rs` 核对远端状态并执行唯一的仓库写入。`src/diff.rs` 统一审查、文档测试和合并时的补丁检查。`src/worker.rs` 运行贡献者选定的程序。`src/manager.rs` 和 `src/handlers.rs` 是可替换的本地处理程序。

## Development Setup

日常开发只需 Rust。完整检查还需 `mise` 和模板列出的工具。先阅读本地任务定义，再信任本仓库的配置。

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- --deny warnings
rustup component add clippy rustfmt llvm-tools-preview
mise trust && mise install
mise run init
```

测试使用临时目录、模拟的 GitHub 与模型接口、回环地址和临时凭据。`tests/cli.rs` 还会启动真实的服务进程与客户端。所有测试都应能在依赖已缓存且外网断开的环境中完成。

## Workflow

修改策略时，在 `src/tests` 添加允许和拒绝两种用例。修改远端写入时，检查失败路径是否意外产生了 `PUT`。运行 `mise run fmt` 和 `mise run ci`。模板的版本检查需要 Git 提交历史。新生成的项目在首次提交前可以先运行上面的 Cargo 测试和检查。提交前用 `cargo run --locked -p syndic-check -- examples/pull.json` 检查投稿示例。

## Decisions

- 能力等级和权限由维护者分别授予。新模型先在公开样例上评测，修改授权须有人核验贡献者及其运行环境。
- 远程调用在数据库事务外执行。发出合并请求前再次检查最新版本。发送结果未知时保留人工核对状态。
- 用 [Copier 模板](https://github.com/ciuzhienki/template) 管理工程配置。升级前保留项目自有区域，语言切换时单独核对 `.github/workflows/ci.yml`。
