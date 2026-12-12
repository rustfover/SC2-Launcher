# 坑台账（pitfalls）

> 记录本项目**真实踩过**的坑，供动手前先查。每条固定五段式：**现象 / 根因 / 解法 / 教训 / 日期**。
> 来源：AGENTS.md（2026-12-12 拆册前版本）§10 及散落的「踩过一次」类注记、docs/analysis-*.md 分析报告。
> 日期取原文可考者，考不到写「日期不详」。新坑按第一条的格式追加在末尾。

---

## 示例条目（格式规范，本人写的示范，可作模板）

- **现象**：发布版绿色包在用户机器上双击启动后白屏，WebView2 控制台报 `ERR_CONNECTION_REFUSED`（连接 `http://localhost:5183`）。
- **根因**：`cargo build --release` 没带 `--features custom-protocol`，Tauri 不把 `ui/dist` 内嵌进二进制，运行时去连 devUrl。
- **解法**：release 一律 `pnpm -C ui build && cargo build --release -p miyin-launcher --features custom-protocol`；特征已写进 `src-tauri/Cargo.toml`。
- **教训**：构建命令必须整条复制使用，凭记忆敲就会漏 feature；dev server 存在与否掩盖了这个错。
- **日期**：日期不详（AGENTS.md §5/§14.9 注明「这个坑踩过一次」）。

---

## 1. release 构建白屏（ERR_CONNECTION_REFUSED）

- **现象**：绿色版在无 dev server 的机器上启动白屏，报 `ERR_CONNECTION_REFUSED`（连 `localhost:5183`）。
- **根因**：release 构建未带 `--features custom-protocol`，`ui/dist` 未内嵌进 exe，程序去连 devUrl。
- **解法**：release 必须带 `--features custom-protocol`（见 `src-tauri/Cargo.toml`），且出包前先 `pnpm -C ui build`。
- **教训**：见上方示例条目。相关联坑：出包前不 build 前端，内嵌的就是旧前端。
- **日期**：日期不详。

## 2. PowerShell 改版本号把文件写成 ANSI

- **现象**：改完版本号后 `cargo` 直接报 `path was not valid utf-8`。
- **根因**：PowerShell 的 `Set-Content` 默认按 ANSI 写盘，把中文写成非法字节。
- **解法**：用编辑器以 UTF-8 保存，或用 Python 脚本改。
- **教训**：Windows 上用脚本改含中文的工程文件，写盘编码必须显式指定。
- **日期**：日期不详（AGENTS.md §7.3 注明「踩过一次」）。

## 3. 三个 `dist` 混淆

- **现象**：把 zip、CLI、预览图塞进仓库根 `dist/`，或把 `ui/dist`、`target/release/` 与 `dist/` 当成一回事，投放产物不对。
- **根因**：三处产物路径名字接近：`ui/dist`（Vite 产物，构建时内嵌）、`target/release/`（真正的 exe）、仓库根 `dist/`（本地投放目录，只放单独 exe）。
- **解法**：`dist/SC2Miyin-Launcher.exe` 由 `target/release/miyin-launcher.exe` 改名/复制而来；exe 名不能带空格（带空格会让 msedgewebview2 启动即崩）；CI 发布物由 release.yml 生成，与此无关。
- **教训**：产物去向写进脚本/文档，不要手工挪文件碰运气。
- **日期**：日期不详（AGENTS.md §14.9 注明「踩过混淆」）。

## 4. Tauri 同步命令占死主线程

- **现象**：读压缩包、拷贝大文件或等用户选文件时，窗口「未响应」。
- **根因**：Tauri 2 里同步 `#[tauri::command]` 跑在主线程，把消息泵占死。
- **解法**：命令一律 `#[tauri::command(async)]`；特别长的活再加 `async fn` + `tauri::async_runtime::spawn_blocking`。
- **教训**：新增命令自查 `src-tauri/src/commands/` 里不得出现不带 `(async)` 的 `#[tauri::command]`。
- **日期**：日期不详（AGENTS.md §16 开头注明「踩过的坑」）。

## 5. `.sheet` 对话框样式写在组件局部导致弹窗退化

- **现象**：某处弹窗没有样式，退化成堆在页面末尾的普通方块。
- **根因**：对话框的 `.sheet` 系列样式写在某个组件自己的样式里，别的组件用同名类时拿不到样式。
- **解法**：`.sheet` 系列样式放全局（`ui/src/styles/base.css`）。
- **教训**：跨组件共用的样式一律进全局层，组件局部样式只留组件私有的。
- **日期**：日期不详（AGENTS.md §15.3 注明「踩过一次」）。

## 6. `bindUpdateEvents()` 加 `isDesktop` 判断导致演示模式收不到更新日志

- **现象**：浏览器演示模式下更新日志/进度永远不显示。
- **根因**：给 `bindUpdateEvents()` 加了 `isDesktop` 判断，但浏览器演示模式的桥接同样提供这两个订阅。
- **解法**：不加 `isDesktop` 判断，两个入口统一订阅 `update://log` / `update://progress`。
- **教训**：判断「桌面壳专用」前先确认浏览器演示模式的桥接是否也实现了同一契约。
- **日期**：日期不详（AGENTS.md §15.3）。

## 7. Ring UI 三个坑

- **现象**：控件渲染成原生样式、标签叠字，或动态组件报 `Element type is invalid`。
- **根因**：①用了源码包 `@jetbrains/ring-ui`（`.js` 带裸 JSX，rolldown 不转 `node_modules`）而不是 `@jetbrains/ring-ui-built`；②没手动引 `@jetbrains/ring-ui-built/components/style.css`；③`icon` 传了 `<svg/>` 元素而不是组件类型。
- **解法**：统一用 `ring-ui-built` + 手动引 style.css + `icon` 传组件类型。React 固定 18（19 删了 `findDOMNode`）。
- **教训**：Ring UI 的集成方式三件套缺一不可；`Tabs` 可以用（`children` 即标签，2026-10 实测更正），导入路径无包级 index。
- **日期**：日期不详（Tabs 更正部分标注 2026-10，AGENTS.md §18 注明「都踩过」）。

## 8. 开发者页用 `onCloseRequested` 导致整个启动器关不掉

- **现象**：打开过一次开发者页后，回到启动器点 X 关不掉窗口。
- **根因**：Tauri 的 `onCloseRequested` 按**窗口**注册而非按页面；打开开发者页注册了回调，之后 Tauri 不再自己关窗，交给已经没了的 JS 回调。
- **解法**：别在开发者页用 `onCloseRequested`；拦「打包没完别走」用页面内按钮 + `beforeunload`。
- **教训**：跨页面的窗口级事件要考虑「页面换人后回调还在不在」。
- **日期**：日期不详（AGENTS.md §18 注明「踩过，整个启动器关不掉」）。

## 9. 模组 `mounted` / `in_game` 混用，启动被误拦

- **现象**：没启用的版本一律显示未挂载；用户勾选下次读回来又变未勾；自制战役被「至少启用一个模组」之类的门槛拦住打不开（issue 反馈）。
- **根因**：`variant_mods()` / `all_mods()` 按 `slot.active` 门控 `mounted`，把「用户配置」当成「实际铺盘」；启动拦截读到全 false，把「配置里全挂着」误判成「一个都没挂」。
- **解法**：`mounted`（配置，勾选框状态）与 `in_game`（真的铺进 `<游戏>/Mods/`，按 installed.json 记账）严格分开；挂载由启动器 `sync_mods()` 自己负责，不许给进游戏加模组门槛。
- **教训**：「用户想要的状态」与「系统实际做到的状态」必须是两个字段、两套归属。
- **日期**：日期不详（issue 反馈，AGENTS.md §14.12）。

## 10. 写盘闸门收窄到 Maps/Mods/Interfaces 导致复刻战役装不进去

- **现象**：用户看到「拒绝往 … 写东西」，复刻战役（如 SCMR）整包装不进去（地图要落在 `Maps/Starcraft Mass Recall/…`）。
- **根因**：写盘白名单只收窄到 `Maps` / `Mods` / `Interfaces`，装不下目录内其它合法落点。
- **解法**：闸门改成「SC2 安装目录内随便写」（2026-10 放开），兜底换成「动之前先备份」+「先给用户看预演」。
- **教训**：白名单收得太窄与放得太开一样危险；安全靠备份与预演兜底，不靠目录枚举。
- **日期**：2026-10（闸门放开）。

## 11. 版本比较不保证 `a10 > a9`，永远检测不到更新

- **现象**：预发行版本号 `a1`/`a2` 被当成同一版，更新检查永远提示「已是最新」。
- **根因**：版本比较器没把预发行序号按数值比较；且 Cargo 只认 semver，内外两种写法（`0.1.0-alpha.2` / `0.1.0a2`）不等价。
- **解法**：比较器必须让两种写法等价且 `a10 > a9`；单一事实来源永远是 `Cargo.toml`，对外写法由 `update::version::compact()` 转换。
- **教训**：版本字符串「能比较」不等于「比较得对」，要拿序列样例钉测试。
- **日期**：日期不详（AGENTS.md §15.1）。

## 12. reqwest 默认读环境变量代理 + GitHub API 按 IP 限流

- **现象**：设置里选「直连/关掉代理」实际还在走代理；`check()` 撞 403。
- **根因**：①reqwest 默认自己读环境变量代理，不显式 `no_proxy()` 时 `proxy = None` 会被 `HTTPS_PROXY` 悄悄拉回；②GitHub API 额度按出口 IP 算，国内共享代理 IP 常被用光（实测撞过 403）。
- **解法**：构建客户端显式 `no_proxy()`；`check()` 在代理被限流时自动改直连重试一次并标注。
- **教训**：「显式直连」必须真的绕开所有隐式代理来源；限流要按「换出口重试」设计而不是报错了事。
- **日期**：日期不详（403 为实测，AGENTS.md §15.2）。

## 13. `Maps` / `Mods` 目录不能假设存在

- **现象**：往游戏目录写入时因目录不存在而失败。
- **根因**：`Maps` 与 `Mods` 在首次使用自制内容时才创建；`Banks` / `ArcadeBanks` 仅在产生存档后出现。
- **解法**：写入前按需创建（scnexus 有 `initCCMDirectory()` 专门逻辑）；存档目录按「可能缺失」处理。
- **教训**：SC2 的目录树是「按需生长」的，代码一律按可能缺失处理。
- **日期**：2026-10（本机核实）。

## 14. 加密包没传 `-p` 导致 7-Zip 等键盘输入、界面卡死

- **现象**：解加密包时界面看起来卡死。
- **根因**：调 7-Zip 没显式传 `-p`，7-Zip 在等键盘输入密码。
- **解法**：一律显式传 `-p`（没密码就传空的）；密码用测试模式 `t` 验，验不过返回 `WrongPassword`。
- **教训**：给 CLI 子进程的交互式提示必须预先掐死（显式传参或重定向 stdin）。
- **日期**：日期不详（AGENTS.md §14.8）。

## 15. 内置 7-Zip 回归：`extract_into` 丢失建父目录

- **现象**：v0.1.0a22 起部分用户报「内置 7-Zip 不可用／没有拿到内置 7-Zip 的路径」；老用户因残留完整副本 + `.ready` 不受影响。
- **根因**：提交 `8d3bdef`（统一数据落盘）删掉了 `create_dir_all(parent)`；内嵌资产最后一项 `Lang/zh-cn.txt` 的 `Lang` 子目录不存在，`std::fs::write` 返回 NotFound，两个候选目录全失败，`MIYIN_7Z` 从未设置。首个带缺陷的发布版是 v0.1.0a22。
- **解法**：恢复建父目录，另加「重解一次」「7z i 自检」「提权助手重新准备」（工作区 `sevenzip.rs`）。
- **教训**：`std::fs::write` 不会替调用方建目录；重构落盘逻辑时逐资产核对前置目录；「部分用户正常」要想到本地残留缓存在掩盖故障。
- **日期**：2026-12（缺陷自 v0.1.0a22 引入；详见 docs/analysis-7z-regression.md）。

## 16. `companion` 指针静默丢失，入口不显示

- **现象**：带控制面板的包导入后卡片上没有「进入自定义启动器」入口；`library.json` 里该版本没有 `companion` 键。
- **根因**：①包内 `metadata.json` 不在压缩包根（重打包多套一层目录）或解析失败时只报**警告**，指针静默丢失；②旧构建写入的记录没有该字段，且没有任何已发布 exe 会回填；③两个实例共用数据根时，旧 exe 读入再保存索引会把未知字段抹掉。
- **解法**：换新构建后重新导入一次；回填 `companion` 后下一次写索引才落盘。
- **教训**：「警告」不等于「用户能看见」；serde 忽略未知字段意味着旧版本写回会丢新字段——读写契约要双侧对齐。
- **日期**：2026-12-04（分析出具 docs/analysis-panel-entry.md）。

## 17. 版本号复用导致两个同名不同能力的产物

- **现象**：tag `v0.1.0a25` 指向的构建没有 companion 功能，而测试包 `SC2Miyin-Launcher-0.1.0a25.zip`（`v0.1.0a25-13-gc99e385` 手工打包）有。
- **根因**：同一版本号被复用（tag 之后又有手工打包），产物来源不同、树不同。
- **解法**：静态核验产物哈希与 git tag 对应的树；手工打包须带描述性后缀，不复用已发布的版本号。
- **教训**：版本号是承诺，不是标签纸；对账要以哈希 + tag 树为准，不以文件名为准。
- **日期**：2026-12-05（核验出具 docs/analysis-artifacts.md）。

## 18. 载荷内容根判定：进化地图拍平到 `swarm/` 根后游戏找不到

- **现象**：进化地图被摆到虫心主目录、序章地图被摆进虚空之遗主目录；「AI盟友虫群之心」包拍平到 `swarm/` 根后，游戏在「进化」里找不到地图。
- **根因**：包内相对目录的含义取决于内容根站在哪里（官方目录内 / 官方目录名 / 任意分类目录三种情况）；`evolution/` 是相对虫心战役目录的结构，必须保留这一层。
- **解法**：布局只分析一次（`campaign::package::layout`）产出内容根与镜像判定；落点走判定表 `payload_target`，只看内容根相对路径的开头；普通分类目录（`maps/`）仍拍平。
- **教训**：AGENTS.md 原文称这是「本项目最容易踩的坑」——包结构千奇百怪，判定规则必须挂在真实样本上，每见新形态就补样本。
- **日期**：日期不详（两个真实样本，AGENTS.md §14.5）。
