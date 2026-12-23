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

`donagent` 是一个 Rust 程序，每个子命令对应工作流里的一步。除代理外，它不访问网络：脚本用 `gh` 取得 JSON，程序只负责判断，因此规则都能离线测试。

- `src/proxy.rs` 转发请求，`src/provider.rs` 和 `src/content.rs` 决定哪些请求可以花钱，`src/meter.rs` 读取用量，`src/ledger.rs` 管理预算。
- `src/gate.rs` 检查 Issue 并生成计划，`src/policy.rs` 解析所有者的策略，`src/text.rs` 检查外来文字。
- `src/pack.rs` 把 agent 留下的文件变成补丁，`src/change.rs` 定义改动的标识，`src/record.rs` 汇总记录。
- `src/verify.rs` 给 PR 的证据定级，`src/board.rs` 生成贡献榜。
- `crates/relay` 是容器内唯一的 Donagent 程序，把本地端口接到代理的套接字。它没有依赖，静态链接后可以在任何镜像里运行。
- `agents/` 保存各 CLI 的启动脚本、固定版本和提示词。`scripts/contribute/` 是工作流的步骤，`queries/` 是 GraphQL 查询。

## Development Setup

日常开发只需 Rust 和 Git。完整检查还需 `mise` 和模板列出的工具。先阅读本地任务定义，再信任本仓库的配置。

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- --deny warnings
rustup component add clippy rustfmt llvm-tools-preview
mise trust && mise install
mise run init
```

测试只用临时目录和回环地址，依赖缓存后可以断网运行。容器隔离需要 Docker，用 `scripts/rehearse run hostile` 或 `scripts/rehearse run agy` 在本机预演，也可以交给 Rehearsal 工作流。

## Workflow

修改规则时，同时添加允许和拒绝两种用例。修改代理、容器或启动脚本时，先在 `tests/rehearsal/hostile` 写出对应的攻击。提交前运行 `mise run fmt` 和 `mise run ci`。

贡献者的运行使用 `.github/workflows/donagent.yml` 里固定的提交号，所以改动合并后还没有生效。要发布时另开一个 PR，把这个提交号和 `.github/donagent.toml` 的 `workflows` 一起换成 `main` 上的新提交。打开着的 PR 若有旧版本的记录，先保留旧的提交号，等它们合并后再删。

升级 CLI 时，在 `agents/releases.toml` 里同时更新版本、地址和校验和，再看预演结果。CLI 若使用新的请求字段或内容类型，代理会拒绝并在日志里写出名字，确认它不会联网、读取存储内容或改变计费后再放行。

## Decisions

- 不自建服务器。信任来自 GitHub 的机器、身份和签名。GitHub 会定期删除运行、产物和提交状态，所以需要长期保留的结论写进 PR 评论。
- 不自制签名。贡献者自己的密钥只能证明谁在说话，证明不了模型和用量。
- 记录绑定文件树而不是提交，改写提交说明不会使证据失效，也不需要在 PR 里放指针。
- 代理按字节数预留输入上限。它偏保守，但能保证不超额。
- 固定 GitHub Action 的提交号，因为这些任务经手密钥和签名。其余工程配置来自 [Copier 模板](https://github.com/ciuzhienki/template)。
