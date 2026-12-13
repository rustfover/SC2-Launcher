# PROJECT.md — SC2-Launcher（锈星启动器）

> **AI/新人接续上下文档案**（开发规范 §17.2）。读完本文件即可接手，无需重新分析代码。
> 细则入口：仓库根 [`AGENTS.md`](AGENTS.md)（路由层）→ `docs/agents/` 13 分册；坑台账 [`docs/pitfalls.md`](docs/pitfalls.md)。
> 更新日期：2026-12-12。

## 1. 项目简介与规模

用 Rust 编写的《星际争霸 II》**战役 / Mod / 补丁管理器与启动器**，产品形态借鉴 HMCL 的「启动器即管理中心」。

- 前身 `SC2Miyin-Launcher`（原上游组织仓库，作者已停止维护）；本仓库为 fork 接续维护版（`rustfover/SC2-Launcher`）。
- 当前版本 **1.0.1**（单一事实来源：根 `Cargo.toml`）；约 437 个 Rust 测试 + 前端 vitest。
- 现役维护者即仓库所有者本人（直推 `main` 已经所有者批准，外部贡献者仍走 PR）。

## 2. 技术栈

| 层 | 技术 |
| --- | --- |
| 桌面壳 | Tauri 2（Windows 主目标，WebView2） |
| 后端 | Rust **1.94**（`rust-toolchain.toml` 钉死），edition 2024，MSVC 工具链 |
| 前端 | **React 18 + TypeScript**（不是 Vue），JetBrains Ring UI，Vite，pnpm |
| CI | GitHub Actions：fmt/clippy/test、cargo-deny（advisories+licenses）、前端构建、桌面打包+冒烟 |
| 依赖镜像 | rsproxy（本机 `D:\rust\cargo\config.toml`） |

## 3. 目录与模块职责

```
crates/ruststar-core/   # 领域逻辑：战役库、补丁、7-Zip、更新（check/apply/mirror/net）、错误模型
crates/ruststar-cli/    # 命令行入口
src-tauri/           # Tauri 壳：commands/（命令层）、logging.rs（tracing 落盘）、worker/、
                     # native_panel.rs、sevenzip.rs、webview2_install.rs、platform.rs
ui/                  # React 前端（双入口：用户端 + 开发者页，禁止互相 import）
docs/                # 分册文档（索引：docs/00-目录.md）；pitfalls.md 坑台账
```

## 4. 已完成与验证状态（2026-12-12 体检+修复批次）

- ✅ 26 个 RUSTSEC 安全通告清零（16 升级 + 8 随 zip 9 迁移 + 2 经批准 ignore）
- ✅ `tracing` 结构化日志落盘数据根 `logs/`，按天滚动、7 天清理；**core 层不依赖任何日志 crate**
- ✅ 更新下载校验：`DownloadVerification` 枚举 + `stage_checked()`（冻结 API），sha256 + 官方域白名单
- ✅ `AGENTS.md` 1077 行压缩为 56 行路由层，细则迁入 `docs/agents/` 13 分册（各 ≤158 行）
- ✅ 新增 `docs/00-目录.md` 索引、`docs/pitfalls.md` 坑台账（22 条五段式）、`deny.toml` + CI 门禁
- ✅ `release.yml` 加冒烟步骤（解包→启动→10s 存活检查→杀进程）
- ✅ CI 全绿（commit `31e9701`，5/5 检查通过）；真机冒烟通过（SC2 在 `E:\StarCraft II`，数据根 `E:\ruststar_data`）
- ⏳ 前端图片显示人工确认（进行中）

## 5. 进行中决策

- **更新源已切到本 fork**：`crates/ruststar-core/src/update/check.rs` 的 `REPO` 常量 → `rustfover/SC2-Launcher`（commit `4c635b5`）。此后发版 = 推 tag → release.yml 自动打包发布，用户端即可收到更新。
- UI 侧仍有若干链接指向老仓库（见待办 T2），不影响更新逻辑（更新只走 `REPO` 常量）。
- **换皮·深度档进行中**（2026-12，docs 层已同步；代码层随集成验收 S7/C14 确认）：crate 改名 →
  `ruststar-core` / `ruststar-cli`；数据目录改名 → `ruststar_data`
  （**必须带启动时旧目录自动迁移 + 失败回滚**）；应用标识符 → `io.github.rustfover.ruststar`；
  导出子目录 → `RustStar/`。
- **显示层改名「肥鱼启动器」（2026-12-13）**：换皮验收时用户定版——看板娘图全换鲸鱼娘
  （源图 22 张选 4 张，`ui/public/miyin/` 同名覆盖）、窗口标题/顶栏文案/托盘改「肥鱼启动器」、
  exe 包名改 `feiyu-launcher`（发布产物「肥鱼启动器.exe」，见 release.yml）。
  **内部技术名不动**：crate 仍 ruststar-core/cli、数据目录仍 `ruststar_data`、identifier 仍
  `io.github.rustfover.ruststar`、「锈星格式/锈星包」等格式语义名保留。

## 6. 待办

| # | 状态 | 事项 |
| --- | --- | --- |
| T1 | ✅ | **换皮·轻量档**：窗口标题/productName（`tauri.conf.json`）、UI 中文文案「锈星」、应用图标（`src-tauri/icons/`，有再生成脚本）、发布产物名。改完用户可见的一切即新名，功能零影响 |
| T2 | ✅ | **老仓库链接清理**：`UpdatePanel.tsx:95` 兜底 URL、`startup-announcements.json`、`useShellEffects.ts:132`、根 `Cargo.toml` repository 字段、`docs/metadata.md:27`（release-notes 历史文件**不改**，留档案） |
| T3 | ✅ | **换皮·深度档**：crate 改名（ruststar-core/ruststar-cli）、数据目录改名（`ruststar_data`，**带启动时旧目录自动迁移 + 失败回滚**）、导出子目录 `RustStar/`、标识符 `io.github.rustfover.ruststar` |
| T4 | ⏳ | docs 根目录散文件（analysis-\*、review/、design/ 等 ~18 个）超开发规范 §17.1「散文件 ≤5」上限，发版前合并归档 |
| T5 | ✅ | 前端图片人工确认 —— 鲸鱼娘 4 张已替换（2026-12-13），源图归档 `docs/design/brand/`，候选集在 `D:\Desktop\肥鱼\`（22 张，未入库） |
| T6 | ✅ | 内部 env 命名债务清理：`MIYIN_TEMP`、`miyin-tray` 等兼容语义保留的内部标识符，低优先级，择机统一改名 —— **内部标识符已统一 ruststar，格式层写新读旧（2026-12-13 完成）** |

## 7. 重要设计决策表

| 决策 | 理由 |
| --- | --- |
| core 层不依赖任何日志 crate，日志只在壳层（src-tauri）初始化 | 领域库保持纯净，CLI/Tauri/测试各自决定日志策略 |
| 下载校验用 `DownloadVerification` 枚举 + `stage_checked()` 冻结契约 | 非官方源/无摘要的「降级信号」要穿透到 UI 提示层，不能在 core 静默吞掉 |
| 更新源白名单只认 `github.com` / `objects.githubusercontent.com` 裸域 | 防镜像劫持与 `github.com.evil.com` 前缀伪装 |
| release 构建开 LTO + codegen-units=1 + opt-level="s" | 桌面分发产物优先体积；代价是编译慢（CI 已接受） |
| 依赖升级遇 RUSTSEC：逐包 `cargo update -p`，不整体 `cargo update` | 控制变更面，审查粒度可控 |
| AGENTS.md 压缩为 ≤60 行路由层，细则按主题分册 | 分册 ≤200 行硬标准（规范 §17.7），AI 读得全 |
| 两个前端入口（用户端/开发者页）禁止互相 import | 边界隔离，开发者页不得进入发布路径 |
| 换皮至锈星 RustStar（2026-12，取代原品牌） | fork 接续维护，绑定维护者个人品牌 |
| 数据目录改名 → `ruststar_data`，启动时自动迁移旧目录、失败回滚 | 改名需保老用户数据，带回滚防「数据丢失」 |

## 8. 运行 / 构建 / 测试命令

```bash
# 后端（先装 MSVC BuildTools + rustup 1.94）
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace                     # 领域逻辑测试集中在 ruststar-core

# 前端
pnpm -C ui install
pnpm -C ui dev                             # 浏览器演示模式：无需桌面壳，自带示例数据
pnpm -C ui build                           # tsc 类型检查 + 双入口打包到 ui/dist
pnpm -C ui test                            # vitest

# 桌面端调试 / 发布
cargo run -p ruststar-launcher                # 调试（配合 pnpm -C ui dev）
cargo build --release -p ruststar-launcher --features custom-protocol   # 发布必须带此 feature
```

## 9. 环境注意事项

- **版本号红线**：单一事实来源永远是根 `Cargo.toml`；版本比较必须认 `a10 > a9`（紧凑写法，否则永远检测不到更新）——`docs/agents/11-自动更新与命令层.md` §15.1。
- **发布红线**：release 构建必须带 `--features custom-protocol`，否则白屏（坑台账有记录）。
- **写盘安全**：写/删目标必须在 SC2 安装目录内，动之前先备份、先给用户看（`docs/agents/05-SC2领域知识.md` §10.5）。
- **7-Zip 无回退**：压缩只认内嵌 7-Zip，缺了直接报 `Error::SevenZip`，不做静默降级。
- **本机工具链**：rustup + cargo 在 `D:\rust\`（rsproxy 镜像）；MSVC BuildTools 2022；Node 22 + pnpm 12（npmmirror）。
- **网络**：CI 在 GitHub Actions 无感；本机访问 GitHub API 需走本机代理。
