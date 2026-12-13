# 分册 03 · 编码规范与 Git 规范

> 来源：AGENTS.md §6–§7（原行 151–271）原文迁入，措辞未改动。路由入口见仓库根 AGENTS.md。

## 6. 编码规范

- **格式**：一律 `rustfmt`（行宽 100，见 `.editorconfig`）；不要手工对齐、不要提交未格式化代码。
- **Lint**：`clippy -D warnings` 必须零告警；确实需要豁免时用 `#[allow(...)]` 并**就近写理由**。
- **命名**：遵循 Rust 惯例，标识符用英文；面向用户的文案用中文（后续走 i18n）。
- **用户可见文案一律书面语**：界面、错误串、原生对话框都用陈述句；不用「搞 / 弄 / 搞定 / 多半 /
  试试 / 一下 / 删了 / 关掉它 / 别…」这类口语，也不用第二人称劝告。错误提示写明
  「发生了什么 + 可执行的动作」。新增文案按这条自检，别把注释里的口吻带进界面。
- **文档注释**：对外可见的 `pub` 项必须有 `///` 注释；模块顶部写职责说明。
- **错误处理**：
  - 可恢复错误返回 `Result`，**禁止**用 `panic!`/`unwrap()` 处理用户环境问题（路径不存在、权限不足、文件损坏等）。
  - `unwrap()` / `expect()` 仅允许出现在测试、或已在上一行证明不可能失败的位置，并写明原因。
- **unsafe**：默认禁止。确需使用时必须附 `// SAFETY:` 说明前置条件。
- **路径处理**：统一用 `std::path`；注意 Windows 长路径（>260）与中文路径；不要用字符串拼接路径分隔符。
- **平台分支**：与平台相关的实现集中到独立模块（如 `platform/win.rs`），不要散落在业务逻辑里。
- **测试**：
  - 单元测试放同文件 `#[cfg(test)] mod tests`；集成测试放 `tests/`。
  - 涉及文件系统的一律用 `tempfile`，**禁止**在真实 SC2 安装目录里做测试。
  - 修复 Bug 时必须补一个能复现该 Bug 的测试。
- **文件大小**：单份源码文件（**含内联测试**）不得超过 **800 行** —— 超过就是严重过耦合，必须拆。
  门禁：`python scripts/check-file-size.py 800`（只告警；提交前应为空，或你知道每一份为什么留着）。
  拆分时公共 API 用 `pub use` 原样转发，别顺手改调用方。

---

## 7. Git 规范

### 7.1 分支模型：一律走 PR

| 分支 | 用途 | 谁能合进来 |
| --- | --- | --- |
| `main` | **唯一长期分支**：日常集成 + 稳定发布 | `feat/*` `fix/*` `chore/*` `docs/*` 的 PR |
| 短分支 | `feat/*` / `fix/*` / `chore/*` / `docs/*`，合入后删除 | — |

流向固定：`feat/*` → `main` → tag。没有 `dev`，也没有 `release` 长期分支。

**为什么是单主线**：项目当前是单人维护、发版频繁；`dev` 只多一层搬运，
每次推进还要防 squash 分叉（见下文的旧坑）。短分支 → main 已经能满足
「改动经过 PR 与 CI」的目的；发版只是 main 上的一个版本号提交 + tag。

> [!IMPORTANT]
> **除非用户明确说明，不得发布 PR。** 改动先待在分支上（推分支没问题），
> 开 PR 要等一句明确的话。这条是让「什么时候把一个改动摆上台面」由人决定。

> **代理不许代替维护者 merge。** PR 只能由维护者自己合 —— 代理负责的是：开 PR、
> 跑门禁、把**真跑过的**验证输出贴进 PR 描述，然后停下等。合不合、什么时候合，由人决定。
> （这条是用户明确定下的规矩：合并是"接收这份改动"的动作，只有人能做。）

> [!IMPORTANT]
> **不要每改一点就往远端推。** 提交先留在本地，等维护者说「推」的时候再**一次性**推上去。
> （2026-10 维护者明确：改完别顺手 push。代理的默认动作是本地提交，不是同步远端。）

> [!IMPORTANT]
> **不要直接往 `main` 推。** `main` 开了分支保护，只能通过 PR 合入。
> 要临时绕过时用 `enforce_admins`（只有维护者能做，且别常用）。

推 PR 之后 CI 会拦两件事（见 `.github/workflows/pr.yml`）：

1. **PR 标题必须是 Conventional Commits**（规则见 §7.2，主题行 ≤ 80 字符）
2. **目标分支是 `main`** —— 短分支都可以直接开向 main；不许把 `main` / `release` 倒灌回 main

PR 模板在 `.github/PULL_REQUEST_TEMPLATE.md`，请把**真跑过的**验证命令输出贴进去，
而不是写「应该没问题」。

**为什么改成 PR**：改动合入前得有人或 CI 看一眼。直接在 `main` 上改的话，
CI 红着也能进仓库，出了事只能靠回忆当时干了什么。

### 7.2 提交信息 — Conventional Commits

格式：`<type>(<scope>): <subject>`（与参考项目 scnexus 的提交风格保持一致）

- `type`：`feat` | `fix` | `chore` | `refactor` | `docs` | `test` | `build` | `ci` | `perf`
- `scope`：模块名，如 `core`、`install`、`ui`、`ci`、`deps`
- 示例：
  - `feat(core): 从注册表发现星际争霸 II 安装路径`
  - `fix(install): 修正 CustomCampaigns 目录不存在时的崩溃`
  - `chore(deps): 升级 tauri 至 2.x`

**要求**：一个提交只做一件事；**禁止**把格式化改动与功能改动混在同一提交里；主题行不超过 72 字符。

### 7.3 发布

版本号遵循 SemVer；预发行用 **紧凑写法** `0.1.0a2`（内部是 `0.1.0-alpha.2`，见 §15.1）。

发版流程：

1. 改版本号，**三处必须一致**：
   `Cargo.toml` 的 `[workspace.package] version`、`ui/package.json`、
   `src-tauri/tauri.conf.json`。
2. 写发行说明 `docs/release-notes/v<版本>.md` —— CI 会把它作为 Release 正文，
   **文件名必须与 tag 完全对应**（`v0.1.0a2` 对 `v0.1.0a2.md`）。
3. 更新 `CHANGELOG.md`。
4. **点一遍本版用户可见的全部外链**（发行说明、启动公告、界面入口）——
   批量替换/改名产出的链接只保证字面一致，不保证可达（坑台账 22）。
5. 发版准备开一个短分支 → `main` 的 PR（`main` 受保护，推不上去）：

   ```bash
   gh pr create --base main --head chore/release-0.1.0a4 --title "chore(release): 版本升到 0.1.0a4"
   ```

6. 合并后**从 `main` 打 tag** 并推送，`.github/workflows/release.yml` 会自动构建
   Windows 绿色版并附到 Release。版本号里带字母的（`0.1.0a2` / `0.1.0-alpha.2`）
   会**自动标成预发行**：

   ```bash
   git fetch origin
   git tag -a v0.1.0a4 origin/main -m "0.1.0a4"
   git push origin v0.1.0a4
   ```

不再有 `dev` / `release` 推进 PR；squash 也不会再制造两条长期分支的分叉。

⚠️ **改完版本号务必确认文件仍是 UTF-8**：PowerShell 的 `Set-Content` 默认按 ANSI 写盘，
会把中文写成非法字节 —— `cargo` 会直接报 `path was not valid utf-8`。
用编辑器以 UTF-8 保存，或用 Python 脚本改（踩过一次）。

### 7.4 仓库卫生

- ❌ 不提交：`target/`、`node_modules/`、构建产物、`reference/`、本地配置（详见 `.gitignore`）。
- ✅ 提交：`Cargo.lock`、`.gitattributes`、`.editorconfig`、CI 配置。
- 行尾统一 LF（由 `.gitattributes` 保证），避免 Windows/Unix 贡献者产生噪声 diff。

---
