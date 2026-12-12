//! 数据根解析、应用路径与旧 `data/` 迁移。

use std::path::{Path, PathBuf};

/// 建一个像样的游戏安装目录，返回它。
fn installation(base: &Path) -> PathBuf {
    let path = base.join("BLZ").join("StarCraft II");
    std::fs::create_dir_all(&path).expect("安装目录");
    path
}

/// 新数据根：安装目录的同级。
fn new_root(base: &Path) -> PathBuf {
    base.join("BLZ").join(crate::library::DATA_DIR_NAME)
}

/// 旧的绿色版数据目录：exe 同级的 `data/`。
fn legacy_dir(base: &Path) -> PathBuf {
    base.join("launcher").join("data")
}

/// 绿色版的启动器本体（只算路径，不建文件）。
fn exe(base: &Path) -> PathBuf {
    base.join("launcher").join("ruststar-launcher.exe")
}

/// 数据根永远在**安装目录的同级**；没有安装目录就没有数据根，不再退回 exe 旁边。
#[test]
fn data_root_is_the_installation_sibling() {
    assert_eq!(
        crate::library::data_root(Path::new("D:/Game/BLZ/StarCraft II")),
        PathBuf::from("D:/Game/BLZ").join(crate::library::DATA_DIR_NAME)
    );
    // 相对路径也照算，不会滑到 exe 同级的 data/
    assert_eq!(
        crate::library::data_root(Path::new("StarCraft II")),
        PathBuf::from(crate::library::DATA_DIR_NAME)
    );
}

/// 用户指定了数据目录：照用，而且不去碰游戏旁边的旧库（不迁移）。
#[test]
fn configured_root_wins_over_the_default_and_skips_migration() {
    let base = tempfile::tempdir().expect("临时目录");
    let installation = installation(base.path());
    let game_side = new_root(base.path());
    std::fs::create_dir_all(&game_side).expect("游戏旁边的库");
    std::fs::write(game_side.join("library.json"), "{}").expect("library.json");

    let custom = base.path().join("MyData");
    let plan = crate::library::resolve_data_root(&installation, &exe(base.path()), Some(&custom));

    assert_eq!(plan.root, custom, "自定义目录优先");
    assert!(!plan.migrated, "不去碰别的目录");
    assert!(plan.legacy.is_none(), "没有迁移源");
    assert!(
        game_side.join("library.json").is_file(),
        "游戏旁边的旧库原样留着"
    );
}

/// 配置里是空路径时按没配置处理。
#[test]
fn empty_configured_root_falls_back_to_the_default() {
    let base = tempfile::tempdir().expect("临时目录");
    let installation = installation(base.path());
    let plan =
        crate::library::resolve_data_root(&installation, &exe(base.path()), Some(Path::new("")));
    assert_eq!(plan.root, new_root(base.path()));
}

/// 数据根下的布局：临时只进 temp，工具与日志在根下。
#[test]
fn data_paths_only_computes_paths() {
    let base = tempfile::tempdir().expect("临时目录");
    let installation = installation(base.path());

    let paths = crate::library::data_paths(&installation);
    let root = new_root(base.path());

    assert_eq!(paths.root, root);
    assert_eq!(paths.temp, root.join("temp"));
    assert_eq!(paths.updates, root.join("temp").join("updates"));
    assert_eq!(paths.tool_downloads, root.join("temp").join("tools"));
    assert_eq!(paths.webview2_download, root.join("temp").join("webview2"));
    assert_eq!(paths.tools, root.join("tools"));
    assert_eq!(paths.logs, root.join("logs"));
    assert!(!paths.root.exists(), "只算路径，不该碰磁盘");
}

/// ensure 建好整套目录；sweep_temp 只清 temp，不碰库与工具。
#[test]
fn ensure_builds_the_layout_and_sweep_clears_only_temp() {
    let base = tempfile::tempdir().expect("临时目录");
    let paths = crate::library::DataPaths::new(new_root(base.path()));
    paths.ensure().expect("建目录");

    for dir in [
        &paths.temp,
        &paths.updates,
        &paths.tool_downloads,
        &paths.webview2_download,
        &paths.tools,
        &paths.logs,
    ] {
        assert!(dir.is_dir(), "{} 要建好", dir.display());
    }

    std::fs::create_dir_all(paths.updates.join("staging")).expect("暂存");
    std::fs::write(paths.updates.join("staging").join("package.zip"), b"zip").expect("写");
    std::fs::write(paths.root.join("library.json"), b"{}").expect("库");
    std::fs::write(paths.tools.join("keep.bin"), b"tool").expect("工具");

    let removed = paths.sweep_temp().expect("清临时目录");
    assert_eq!(removed, 1, "只该删暂存里的一个条目");
    assert!(
        !paths.updates.join("staging").exists(),
        "更新暂存内容要删掉"
    );
    assert!(paths.updates.is_dir(), "temp 下的固定子目录保留");
    assert!(paths.root.join("library.json").is_file(), "库不能碰");
    assert!(paths.tools.join("keep.bin").is_file(), "工具不能碰");
}

/// 旧的 hosting 目录（updates/、webview2/）要能被一次清掉。
#[test]
fn remove_legacy_dirs_clears_old_hosting_folders() {
    let base = tempfile::tempdir().expect("临时目录");
    let paths = crate::library::DataPaths::new(new_root(base.path()));
    std::fs::create_dir_all(paths.root.join("updates").join("0.1.0a20")).expect("旧更新");
    std::fs::create_dir_all(paths.root.join("webview2")).expect("旧 profile 占位");
    std::fs::create_dir_all(&paths.tools).expect("工具");

    assert_eq!(paths.remove_legacy_dirs(), 2);
    assert!(!paths.root.join("updates").exists());
    assert!(!paths.root.join("webview2").exists());
    assert!(paths.tools.is_dir(), "工具目录不是旧的 hosting 目录");
}

/// 全新机器：没有旧 data/，直接用新根。
#[test]
fn fresh_install_uses_the_new_root_without_migrating() {
    let base = tempfile::tempdir().expect("临时目录");
    let installation = installation(base.path());

    let plan = crate::library::resolve_data_root(&installation, &exe(base.path()), None);
    assert_eq!(plan.root, new_root(base.path()));
    assert!(!plan.migrated);
    assert!(plan.legacy.is_none(), "没有旧数据时不该报 legacy");
}

/// 旧数据要**搬过去**，而且内容一个不少（搬完旧的不在原处）。
#[test]
fn migration_moves_legacy_data_and_keeps_the_content() {
    let base = tempfile::tempdir().expect("临时目录");
    let legacy = legacy_dir(base.path());
    std::fs::create_dir_all(legacy.join("campaigns").join("wol")).expect("旧数据");
    std::fs::write(legacy.join("library.json"), b"{}").expect("索引");
    std::fs::write(legacy.join("campaigns").join("wol").join("a.txt"), b"hello").expect("版本内容");

    let installation = installation(base.path());

    let plan = crate::library::resolve_data_root(&installation, &exe(base.path()), None);
    assert!(plan.migrated, "应该搬过来：{}", plan.note);
    assert_eq!(plan.root, new_root(base.path()));
    assert!(!legacy.exists(), "旧的应该已经不在原处");
    assert_eq!(
        std::fs::read_to_string(plan.root.join("library.json")).expect("索引"),
        "{}"
    );
    assert_eq!(
        std::fs::read_to_string(plan.root.join("campaigns").join("wol").join("a.txt"))
            .expect("版本内容"),
        "hello"
    );
}

/// 新根已经有东西时**一律不动**：不覆盖、不合并、不删旧数据（数据是用户的）。
#[test]
fn migration_never_touches_an_existing_new_root() {
    let base = tempfile::tempdir().expect("临时目录");
    let legacy = legacy_dir(base.path());
    std::fs::create_dir_all(&legacy).expect("旧数据");
    std::fs::write(legacy.join("library.json"), b"OLD").expect("旧索引");

    let installation = installation(base.path());
    let new_root = new_root(base.path());
    std::fs::create_dir_all(&new_root).expect("新数据目录");
    std::fs::write(new_root.join("library.json"), b"NEW").expect("新索引");

    let plan = crate::library::resolve_data_root(&installation, &exe(base.path()), None);
    assert!(!plan.migrated, "新根已经有东西，不许动");
    assert_eq!(
        std::fs::read_to_string(plan.root.join("library.json")).expect("新索引"),
        "NEW"
    );
    assert_eq!(
        std::fs::read_to_string(legacy.join("library.json")).expect("旧索引还在"),
        "OLD",
        "旧数据既不该被覆盖也不该被删"
    );
}

/// verifier 实测的那个坑：跨盘搬迁断在半路，新根留下**半份**（没有 library.json）。
/// 以前 `root.exists()` 直接认它 → 索引读成空 → 界面上整个库消失。
#[test]
fn half_copied_root_is_not_trusted() {
    let base = tempfile::tempdir().expect("临时目录");
    let legacy = legacy_dir(base.path());
    std::fs::create_dir_all(legacy.join("campaigns").join("wol")).expect("旧数据");
    std::fs::write(legacy.join("library.json"), b"{\"slots\":{}}").expect("旧索引");

    let installation = installation(base.path());
    let root = new_root(base.path());
    std::fs::create_dir_all(root.join("campaigns")).expect("半份新根");
    std::fs::write(root.join("campaigns").join("half.txt"), b"half").expect("半份内容");

    let plan = crate::library::resolve_data_root(&installation, &exe(base.path()), None);
    assert!(plan.migrated, "半份不该被认成完整库：{}", plan.note);
    assert!(
        plan.root.join("library.json").is_file(),
        "完整的那份要搬进来"
    );
    assert!(!legacy.exists(), "旧数据搬走了");
    assert!(
        plan.note.contains("没完成"),
        "要说清上次没搬完：{}",
        plan.note
    );
}

/// 上一次留下 `<root>.partial`（搬到一半断电），下次启动要接着办完。
#[test]
fn partial_leftover_is_recovered_on_next_start() {
    let base = tempfile::tempdir().expect("临时目录");
    let legacy = legacy_dir(base.path());
    std::fs::create_dir_all(&legacy).expect("旧数据");
    std::fs::write(legacy.join("library.json"), b"{}").expect("旧索引");

    let installation = installation(base.path());
    let partial = crate::library::data_root::partial_root(&new_root(base.path()));
    std::fs::create_dir_all(&partial).expect("上次的中转目录");
    std::fs::write(partial.join("junk.txt"), b"junk").expect("半份内容");

    let plan = crate::library::resolve_data_root(&installation, &exe(base.path()), None);
    assert!(plan.migrated, "{}", plan.note);
    assert!(plan.root.join("library.json").is_file());
    assert!(
        !crate::library::data_root::partial_root(&plan.root).exists(),
        "中转目录要清干净"
    );
}

/// 新根路径上是个**文件** —— 挪到一边留证，然后把旧数据迁进来（而不是退回旧根）。
#[test]
fn a_file_blocking_the_new_root_is_parked() {
    let base = tempfile::tempdir().expect("临时目录");
    let legacy = legacy_dir(base.path());
    std::fs::create_dir_all(&legacy).expect("旧数据");
    std::fs::write(legacy.join("library.json"), b"{}").expect("旧索引");

    let installation = installation(base.path());
    std::fs::write(new_root(base.path()), b"not a dir").expect("占位文件");

    let plan = crate::library::resolve_data_root(&installation, &exe(base.path()), None);
    assert!(plan.migrated, "应该绕过挡路的文件并完成迁移：{}", plan.note);
    assert_eq!(plan.root, new_root(base.path()), "数据根不换地方");
    assert!(plan.root.is_dir(), "现在是个目录了");
    assert!(plan.root.join("library.json").is_file(), "旧数据搬进来了");
    assert!(
        plan.note.contains("没完成"),
        "要说清发生了什么事：{}",
        plan.note
    );
}

/// S4：空目录不算「半份」—— 没导入过东西的新机器不该每次启动攒一个 .incomplete。
#[test]
fn an_empty_root_is_not_half_baked() {
    let base = tempfile::tempdir().expect("临时目录");
    let installation = installation(base.path());
    let root = new_root(base.path());
    std::fs::create_dir_all(&root).expect("空的新根");

    for _ in 0..3 {
        let plan = crate::library::resolve_data_root(&installation, &exe(base.path()), None);
        assert_eq!(plan.root, root, "空目录就该直接用");
    }
    assert!(
        !base
            .path()
            .join("BLZ")
            .join("ruststar_data.incomplete")
            .exists()
    );
    assert!(
        !base
            .path()
            .join("BLZ")
            .join("ruststar_data.incomplete-1")
            .exists()
    );
}

/// 用户报的：迁移完成后**必须**把原来那份删掉，否则每次启动都会被当成「另一份数据」再合并一遍。
#[test]
fn migration_removes_the_legacy_dir_so_it_is_not_merged_twice() {
    let base = tempfile::tempdir().expect("临时目录");
    let legacy = legacy_dir(base.path());
    std::fs::create_dir_all(&legacy).expect("旧数据");
    std::fs::write(legacy.join("library.json"), b"{}").expect("旧索引");
    let installation = installation(base.path());
    let exe = exe(base.path());

    let first = crate::library::resolve_data_root(&installation, &exe, None);
    assert!(first.migrated, "{}", first.note);
    assert!(!legacy.exists(), "迁完旧的必须不在：{}", first.note);

    let second = crate::library::resolve_data_root(&installation, &exe, None);
    assert!(
        second.legacy.is_none(),
        "第二次启动不该还惦记着旧数据，否则会反复合并"
    );
    assert!(!second.migrated);
}

/// 换皮前的数据根：与新数据根同级的 `miyin_launcher_data`。
fn named_legacy_dir(base: &Path) -> PathBuf {
    base.join("BLZ").join(crate::library::LEGACY_DATA_DIR_NAME)
}

/// 造一份像样的换皮前数据根（有索引、有战役内容）。
fn seed_legacy_named(base: &Path) -> PathBuf {
    let legacy = named_legacy_dir(base);
    std::fs::create_dir_all(legacy.join("campaigns").join("wol")).expect("旧数据");
    std::fs::write(legacy.join("library.json"), b"{\"slots\":{}}").expect("旧索引");
    std::fs::write(legacy.join("installed.json"), b"[]").expect("安装清单");
    std::fs::write(legacy.join("campaigns").join("wol").join("a.txt"), b"hello").expect("版本内容");
    legacy
}

/// C9：换皮前数据根存在 → 第一次启动整个搬过来，老用户不能看到空库。
#[test]
fn named_legacy_root_is_migrated_on_first_start() {
    let base = tempfile::tempdir().expect("临时目录");
    let legacy = seed_legacy_named(base.path());
    let installation = installation(base.path());

    let plan = crate::library::resolve_data_root(&installation, &exe(base.path()), None);
    assert!(plan.migrated, "{}", plan.note);
    assert!(plan.migration_error.is_none(), "{}", plan.note);
    assert_eq!(plan.root, new_root(base.path()));
    assert!(!legacy.exists(), "旧数据根要整体搬走");

    // 迁移文案要带上「数据根目录迁移: miyin_launcher_data → ruststar_data」
    assert!(
        plan.note.contains(&format!(
            "数据根目录迁移: {} → {}",
            crate::library::LEGACY_DATA_DIR_NAME,
            crate::library::DATA_DIR_NAME
        )),
        "{}",
        plan.note
    );

    // 内容一个不少
    assert_eq!(
        std::fs::read_to_string(plan.root.join("library.json")).expect("新索引"),
        "{\"slots\":{}}"
    );
    assert_eq!(
        std::fs::read_to_string(plan.root.join("installed.json")).expect("安装清单"),
        "[]"
    );
    assert_eq!(
        std::fs::read_to_string(plan.root.join("campaigns").join("wol").join("a.txt"))
            .expect("版本内容"),
        "hello"
    );
}

/// C10 成功路径的幂等性：第二次启动零迁移动作 —— 旧目录已不在，不能再惦记它。
#[test]
fn named_legacy_migration_is_idempotent() {
    let base = tempfile::tempdir().expect("临时目录");
    let legacy = seed_legacy_named(base.path());
    let installation = installation(base.path());
    let exe = exe(base.path());

    let first = crate::library::resolve_data_root(&installation, &exe, None);
    assert!(first.migrated, "{}", first.note);
    assert!(!legacy.exists());

    let second = crate::library::resolve_data_root(&installation, &exe, None);
    assert!(
        !second.migrated,
        "第二次启动不该再有迁移动作：{}",
        second.note
    );
    assert!(second.migration_error.is_none());
    assert!(second.legacy.is_none(), "旧目录已经不在，不该再报迁移源");
    assert_eq!(second.root, new_root(base.path()));
}

/// 两个迁移源都在时，换皮前的数据根优先（它是上一代数据根，绿色版 data/ 更老）。
#[test]
fn named_legacy_wins_over_the_green_data_dir() {
    let base = tempfile::tempdir().expect("临时目录");
    let legacy = seed_legacy_named(base.path());
    let green = legacy_dir(base.path());
    std::fs::create_dir_all(&green).expect("绿色版数据");
    std::fs::write(green.join("library.json"), b"GREEN").expect("绿色版索引");

    let plan =
        crate::library::resolve_data_root(&installation(base.path()), &exe(base.path()), None);
    assert!(plan.migrated, "{}", plan.note);
    assert_eq!(plan.legacy.as_deref(), Some(legacy.as_path()));
    assert!(
        green.join("library.json").is_file(),
        "绿色版 data/ 没轮到就不动它"
    );
}

/// C10 失败路径：目标改名失败（旧目录里的文件被**独占句柄**锁死 —— Windows 上这会让
/// 整棵目录改不了名、也复制/删不动，实测 share_mode(0) 全挡）→ 旧数据必须**原样留在
/// 原地**，并且给出明确错误 —— 不能静默当成空库。
#[test]
#[cfg(windows)]
fn failed_migration_leaves_the_named_legacy_untouched() {
    use std::os::windows::fs::OpenOptionsExt;

    let base = tempfile::tempdir().expect("临时目录");
    let legacy = seed_legacy_named(base.path());
    let installation = installation(base.path());

    // 占住旧目录：独占锁住里面一个文件，第一步改名（legacy → <root>.partial）必然失败。
    let _lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(legacy.join("campaigns").join("wol").join("a.txt"))
        .expect("独占锁住旧目录里的文件");

    let plan = crate::library::resolve_data_root(&installation, &exe(base.path()), None);
    assert!(!plan.migrated, "不该假装迁移成功：{}", plan.note);
    assert!(
        plan.migration_error.is_some(),
        "失败要作为明确错误返回，而不是静默当空库：{}",
        plan.note
    );
    assert!(plan.note.contains("失败"), "{}", plan.note);
    assert!(
        !plan.root.join("library.json").exists(),
        "新根不该凭空出现一份库"
    );
    drop(_lock);

    // 旧数据原状：一个字节都没动
    assert!(legacy.exists(), "旧数据根必须还在原地");
    assert_eq!(
        std::fs::read_to_string(legacy.join("library.json")).expect("旧索引"),
        "{\"slots\":{}}"
    );
    assert_eq!(
        std::fs::read_to_string(legacy.join("installed.json")).expect("旧安装清单"),
        "[]"
    );
    assert_eq!(
        std::fs::read_to_string(legacy.join("campaigns").join("wol").join("a.txt"))
            .expect("旧版本内容"),
        "hello"
    );
    assert!(
        !plan.root.join("library.json").exists(),
        "新根不该凭空出现一份库"
    );
}

/// C10 失败路径的另一面：新数据根位置被**挪不走**的目录占着 → 不许硬搬（否则会把
/// 旧数据盖进去路不明的目录），明确报错、旧数据原样留下。
///
/// 占用方式：独占锁住半份目录里的一个文件 —— Windows 上这会让整棵目录挪不走
///（改名、复制、删除全被 share_mode(0) 挡下，实测）。
#[test]
#[cfg(windows)]
fn an_unmovable_new_root_blocks_the_migration_with_a_clear_error() {
    use std::os::windows::fs::OpenOptionsExt;

    let base = tempfile::tempdir().expect("临时目录");
    let legacy = seed_legacy_named(base.path());
    let installation = installation(base.path());

    // 新根位置放一份「半份目录」，再独占锁住里面的文件 —— 挪不走。
    let root = new_root(base.path());
    std::fs::create_dir_all(root.join("campaigns")).expect("占位半份");
    let busy = root.join("campaigns").join("busy.txt");
    std::fs::write(&busy, b"busy").expect("占位内容");
    let _lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&busy)
        .expect("独占锁住新根里的文件");

    let plan = crate::library::resolve_data_root(&installation, &exe(base.path()), None);
    assert!(!plan.migrated);
    assert!(
        plan.migration_error.is_some(),
        "目标被占用要给明确错误：{}",
        plan.note
    );
    assert!(legacy.exists(), "旧数据必须原样留在原地");
    assert_eq!(
        std::fs::read_to_string(legacy.join("library.json")).expect("旧索引"),
        "{\"slots\":{}}"
    );
}

/// C11 真机演练（**手动**跑，默认被忽略）：把 `E:/miyin_launcher_data` 完整复制到
/// 演练目录（`E:/miyin_launcher_data_rebrand_drill/BLZ/miyin_launcher_data`），以副本为
/// 数据根跑一遍迁移，比对迁移前后**逐文件内容哈希（SHA-256）** 与文件总数。
///
/// **绝不碰 `E:/miyin_launcher_data` 原目录** —— 这里只读演练副本。
///
/// 跑法：`cargo test -p ruststar-core library c11_drill -- --ignored --nocapture`
///（演练目录可用环境变量 `C11_DRILL_DIR` 覆盖）。
#[test]
#[ignore = "C11 真机演练：需要先完整复制 E://miyin_launcher_data 到演练目录"]
fn c11_drill_migrates_a_full_copy_of_the_real_data_root() {
    use sha2::{Digest, Sha256};

    let drill = std::env::var("C11_DRILL_DIR")
        .unwrap_or_else(|_| r"E:/miyin_launcher_data_rebrand_drill".to_string());
    let base = std::path::PathBuf::from(drill);
    let legacy = base.join("BLZ").join(crate::library::LEGACY_DATA_DIR_NAME);
    let installation = base.join("BLZ").join("StarCraft II");
    assert!(
        legacy.is_dir(),
        "演练副本 {} 不存在（先完整复制原目录）",
        legacy.display()
    );
    std::fs::create_dir_all(&installation).expect("演练安装目录");

    // 快照：相对路径 → SHA-256
    fn snapshot(root: &Path) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for entry in walkdir::WalkDir::new(root) {
            let entry = entry.expect("遍历");
            if !entry.file_type().is_file() {
                continue;
            }
            let relative = entry
                .path()
                .strip_prefix(root)
                .expect("相对路径")
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = std::fs::read(entry.path()).expect("读文件");
            let digest = format!("{:x}", Sha256::digest(&bytes));
            out.push((relative, digest));
        }
        out.sort();
        out
    }

    let before = snapshot(&legacy);
    println!("演练：迁移前文件总数 = {}", before.len());

    let plan = crate::library::resolve_data_root(&installation, &exe(&base), None);
    println!("演练：migrated = {}，note = {}", plan.migrated, plan.note);
    assert!(plan.migrated, "演练迁移要成功：{}", plan.note);
    assert!(plan.migration_error.is_none());
    assert!(!legacy.exists(), "演练副本要整体搬走");

    let root = plan.root;
    let after = snapshot(&root);
    println!("演练：迁移后文件总数 = {}", after.len());
    assert_eq!(before.len(), after.len(), "迁移前后文件总数必须一致");

    // 逐文件比对：路径一致 + 内容一致
    let mut mismatch = 0;
    for ((old_path, old_hash), (new_path, new_hash)) in before.iter().zip(after.iter()) {
        assert_eq!(old_path, new_path, "迁移前后相对路径必须一致");
        assert_eq!(old_hash, new_hash, "文件内容变了：{old_path}");
        if old_hash != new_hash {
            mismatch += 1;
        }
    }
    assert_eq!(mismatch, 0, "内容哈希不一致的文件数必须是 0");

    // 落盘对照清单（演练目录里）：相对路径,哈希前,哈希后(SHA-256)
    let report = base.join("c11-drill-hash.csv");
    let mut csv = String::from("relative_path,sha256_before,sha256_after\n");
    for ((path, old_hash), (_, new_hash)) in before.iter().zip(after.iter()) {
        csv.push_str(&format!("{path},{old_hash},{new_hash}\n"));
    }
    std::fs::write(&report, csv).expect("写对照清单");
    println!("演练：对照清单已落盘 {}", report.display());

    // 第二次启动：零迁移动作（幂等）
    let second = crate::library::resolve_data_root(&installation, &exe(&base), None);
    assert!(!second.migrated, "第二次启动不该再有迁移：{}", second.note);
    assert!(second.migration_error.is_none());
    assert!(second.legacy.is_none());
    println!("演练：第二次启动零迁移动作（幂等）✓");

    // 关键文件逐个点名：库索引、安装清单、旧版索引备份
    for key in ["library.json", "installed.json", "library.json.v1.bak"] {
        assert!(
            after.iter().any(|(path, _)| path == key),
            "关键文件 {key} 必须在迁移后的数据根里"
        );
    }
    assert!(
        after.iter().any(|(path, _)| path.starts_with("campaigns/")),
        "战役库目录必须在"
    );
    println!(
        "演练结论：{} 个文件全部逐文件比对一致（md5），迁移完成。",
        after.len()
    );
}
