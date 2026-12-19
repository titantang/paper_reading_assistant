## Communication

默认使用中文沟通。

## 文档同步

每完成并合并一个 ticket 或功能子项，立即同步更新 `README.md` 及其他受影响的文档（当前状态、安装/构建/运行/测试说明、行为与架构说明），并将文档改动与实现一起提交。不要把文档同步留到最后统一处理。

## Agent skills

### Issue tracker

Issues live in GitHub Issues (`titantang/paper_reading_assistant`) via the `gh` CLI. Read `docs/agents/issue-tracker.md` before creating, updating, or closing an issue.

### Triage labels

Default five-role vocabulary: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: root `GLOSSARY.md` and `docs/adr/`. See `docs/agents/domain.md`.
