# 接口与状态

## 投稿

`POST /github/webhook` 接受带签名的 GitHub JSON 事件，最大 1 MiB。`issues` 支持新建、编辑、重开、关闭、删除和转移。`pull_request` 支持新建、编辑、重开、关闭、推送新提交及草稿状态变化。其他事件和动作返回 `ignored`。草稿、已关闭和被拒投稿不产生工作任务。每次可处理的更新都会生成新的 `case_id`，较老事件不能恢复旧权限。两个不同的开放版本具有相同时间戳时转人工核对。

标题最多 100 个 Unicode 字符，单行且至少包含四个字母或数字，汉字计入。正文至少 20 个非空白可见字符，原文最多 4000 个字符。HTML 注释不计入最低长度。最多允许十处 `://`。PR 必须有 `## Summary` 和 `## Tests` 两段，也支持 `## 变更` 和 `## 测试`。每段至少一行实际说明。部分控制字符和常见凭据标记会被拒绝。这些启发式规则不能发现全部秘密、恶意指令或虚假内容。

本地用 `syndic check <event.json>` 或独立的 `syndic-check <event.json>` 检查文本。二者不检查来源。服务端另做签名和项目身份验证。[投稿工作流](../.github/workflows/intake.yml)读取 GitHub 提供的事件文件。

## 志愿者接口

所有 `/v1` 请求都需 `Authorization: Bearer <worker-token>`。请求体为 JSON，最大 128 KiB。`GET /health` 不要求凭据。时间戳是 Unix 秒。

| 方法和路径 | 请求及结果 |
| --- | --- |
| `GET /v1/me` | 当前角色、项目、配置上限、志愿者上限和当天剩余次数 |
| `POST /v1/budget` | `{"daily_claims":2}`，零表示暂停，不能超过配置上限 |
| `POST /v1/claim` | `{"repo":"example/docs","kinds":["test","confirm"]}`，两个字段均可省略。空对象在全部已授权项目中找任务。无可用任务返回 `204` |
| `POST /v1/submit` | `{"receipt":...,"answer":...}`，提交后返回状态。重复提交完全相同的回答是幂等的 |
| `POST /v1/release` | 原样提交 `receipt` 对象。任务可再次领取，已计费次数保留 |
| `GET /v1/cases/{id}` | 管理者可查看投稿、邀请和租约时间、完整报告与历史，参与者仅可查看自己参与的当前案例摘要 |

领取返回 `job`、`expires_at` 和 `receipt`。下面是示意，示例值不能用于提交。

```json
{
  "receipt": {"case_id": 1, "kind": "work", "token": "<private>"},
  "expires_at": 1800000900,
  "job": {
    "kind": "work",
    "subject": {
      "repo": "example/tools",
      "repository_id": 1002,
      "number": 7,
      "author_id": 77,
      "title": "Explain offline installation",
      "body": "Describe an offline installation procedure.",
      "updated": 1800000000,
      "pull": null
    },
    "reports": []
  }
}
```

PR 的 `subject.pull` 包含 `head`、`base` 和 `branch`。`job.suite` 给出仓库要求的测试套件。PR 规划任务带有可邀请的 `reviewers`。`reports` 记录已完成工作的 `worker`、`kind`、`trusted` 和 `answer`。审查和方案任务只看管理者的计划，测试任务不看其他结论，最终决策者可看全部报告。

## 回答

每份 `answer` 必须有 4 到 2000 字符的 `summary`（首尾空白只计入上限） 和一个类型严格匹配的 `output`。服务拒绝额外字段和类型错误。示例见[贡献者指南](volunteers.md)。

| 任务 | `output` 示例 | 条件 |
| --- | --- | --- |
| `plan` | `{"type":"plan_issue","min_level":1,"trusted_only":false}` | 三级可信管理者规划 Issue，等级范围 1 到 3 |
| `plan` | `{"type":"plan_pull","reviewer":"sage"}` | 选择独立的可信审查者 |
| `work` | `{"type":"proposal","pull_number":9,"patch":"..."}` | 方案可只写摘要。可选补丁最多 32000 字节，不会自动应用 |
| `review` | `{"type":"review","approved":true}` | 至少二级的可信 agent |
| `test` | `{"type":"test","suite":"docs","passed":true}` | 仓库信任且支持指定套件的节点 |
| `replicate` | `{"type":"test","suite":"docs","passed":true}` | 允许社区复测的项目，结果只供参考 |
| `confirm` | `{"type":"test","suite":"docs","passed":true}` | 对有分歧的结果进行第二次独立可信测试 |
| `decide` | `{"type":"decision","action":"merge"}` | PR 审查和可信测试都通过，分歧已解决，服务还会核实远端 |

管理者在 `plan` 或 `decide` 阶段可以选择 `manual`。`decide` 还可选 `request_changes`，Issue 可选 `accept_proposal`。决策只影响本服务中的状态。唯一可能写入 GitHub 的动作是经过[合并检查](operations.md)的 `merge`。

## 调度与失效

1. 每个版本从有剩余额度且空闲的合格三级管理者中随机抽一位。全部暂时忙碌或暂停时，下一位符合条件的管理者可直接领取。受邀者优先领取，超过 `invitation_seconds` 后允许同角色的其他合格成员接手。原管理者优先领取最终决策。投稿作者、处理者、审查者和测试者按 `owner_id` 隔离。没有独立管理、审查和可信测试组合的 PR，或无人符合计划要求的 Issue，转人工处理。
2. 每个工作身份一次只能持有一份租约。多仓库按当天最近一次领取的先后轮转，项目内按案例编号查找。每次领取同时消耗个人和项目各一次额度，归还和超时均不退款。租约到期后无法再交新结果，在下次领取时回收。必需任务达到 `max_attempts` 后转人工。
3. 社区复测是可选项。同一所有者在该项目已有可信身份时，不能用另一身份参加社区复测。可信结论齐全后不再等待未领取的复测。已经领取的复测等待到提交或过期。如果社区报错而可信测试与审查都通过，有其他独立可信测试者时创建 `confirm`。只有独立复测通过才恢复合并资格。没有独立人选或可信测试失败时禁止自动合并。
4. `active` 表示还在处理。`accepted` 是管理者接受了方案。`changes_requested` 等待新版本，`manual` 需要人工处理。`queued`、`verifying`、`sending` 是合并过程，`merged` 表示成功，`uncertain` 需要核对远端。新版本使旧租约和报告失去效力。
5. `401` 表示凭据或签名错误，`403` 表示授权不足，`409` 表示过期、版本冲突或决策不满足条件，`413` 表示请求过大，`422` 表示字段或任务类型不匹配。内容不合格的有效 GitHub 投递会返回 `200` 和 `rejected` 及原因，避免反复重投。
