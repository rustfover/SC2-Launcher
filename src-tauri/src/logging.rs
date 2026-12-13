//! 全局日志：tracing 落 `<数据根>/logs/ruststar-launcher.log`，按日滚动，旧文件保留 7 天。
//!
//! 订阅器**只在这层初始化**（AGENTS 的 C3 硬标准：ruststar-core 不许依赖任何日志 crate）。
//! release 是 `windows_subsystem = "windows"`（main.rs:2），没有控制台 —— 日志文件
//! 就是排查「启动失败 / 白屏 / 挂载没生效」的唯一出口，这正是本次改造的意义。
//!
//! 两条初始化路径：
//! - [`init`]：正常启动，数据根定下来之后调用（lib.rs `run`）；
//! - [`init_for_worker`]：提权助手模式，日志目录从父进程继承（[`LOG_DIR_ENV`]），
//!   父进程在 `run` 里初始化完就把目录塞进环境变量，助手进程 spawn 时自动带走。
//!
//! 日志线程的 [`WorkerGuard`] 必须活到进程退出：它一 drop，后台写盘线程就停，
//! 缓冲里没刷盘的行就丢了 —— 调用方把它接到进程生命周期上（`run` 的局部变量）。

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// 旧日志保留天数：按日滚动每天一个 `ruststar-launcher.log.YYYY-MM-DD`，
/// tracing-appender 不管清理，启动时在这里把超过保留期的删掉。
pub(crate) const LOG_RETENTION_DAYS: u64 = 7;

/// 日志文件名（固定；按日滚动产生的旧文件是 `<名字>.<日期>`）。
const LOG_FILE_NAME: &str = "ruststar-launcher.log";

/// 提权助手继承日志目录用的环境变量（`std::env::set_var` 由 `run` 在 UNSAFE 块里设置）。
pub(crate) const LOG_DIR_ENV: &str = "RUSTSTAR_LOG_DIR";

/// 初始化全局订阅器（全局只许成功一次，所以只该在启动早期调用一次）。
///
/// 文件层永远在（release 靠它落盘）；控制台层只在 debug 构建开（release 没有
/// 控制台，开了也写不出去）。过滤规则默认 `info`，可用 `RUST_LOG` 覆盖（排障用）。
pub(crate) fn init(log_dir: &Path) -> WorkerGuard {
    let _ = std::fs::create_dir_all(log_dir);
    remove_expired(log_dir);

    // 按日滚动 + 非阻塞写：tracing-appender 自带后台线程，roll 出 `ruststar-launcher.log.日期`
    let (writer, guard) =
        tracing_appender::non_blocking(tracing_appender::rolling::daily(log_dir, LOG_FILE_NAME));
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_ansi(false);

    let registry = tracing_subscriber::registry().with(filter).with(file_layer);
    // debug 构建同时上控制台：`cargo run` 时不用翻文件。
    // release 不加控制台层 —— `windows_subsystem = "windows"` 下写 stderr 无意义。
    #[cfg(debug_assertions)]
    let registry = registry.with(tracing_subscriber::fmt::layer());
    registry.init();

    guard
}

/// 提权助手的轻量初始化：日志目录取父进程继承下来的 [`LOG_DIR_ENV`]。
///
/// 拿不到目录（老版本父进程没设）就返回 None、不装订阅器 —— 此时 tracing 调用
/// 静默丢弃，与改造前「release 无控制台，eprintln 写黑洞」的行为一致。
pub(crate) fn init_for_worker() -> Option<WorkerGuard> {
    let dir: PathBuf = std::env::var_os(LOG_DIR_ENV).map(PathBuf::from)?;
    Some(init(&dir))
}

/// 删掉超过保留期的旧日志（只动 `ruststar-launcher.log.<日期>`，按文件修改时间判断）。
///
/// 保留策略是「≥ [`LOG_RETENTION_DAYS`] 天」：只有修改时间早于「现在 − 保留期」
/// 的滚动文件才删，当天的 `ruststar-launcher.log` 本体永远不动。
fn remove_expired(log_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(log_dir) else {
        return;
    };
    let cutoff = SystemTime::now() - Duration::from_secs(LOG_RETENTION_DAYS * 24 * 60 * 60);
    for entry in entries.flatten() {
        let name = entry.file_name();
        let is_rotated = name
            .to_str()
            .is_some_and(|name| name.starts_with(&format!("{LOG_FILE_NAME}.")));
        if !is_rotated {
            continue;
        }
        let expired = entry
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .is_some_and(|modified| modified < cutoff);
        if expired {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_rotated_logs_are_removed_and_recent_ones_kept() {
        let dir = tempfile::tempdir().expect("临时目录");
        let old = dir.path().join(format!("{LOG_FILE_NAME}.2020-01-01"));
        let fresh = dir.path().join(format!("{LOG_FILE_NAME}.2099-01-01"));
        std::fs::write(&old, "old").expect("写旧日志");
        std::fs::write(&fresh, "fresh").expect("写新日志");
        // 把旧文件的修改时间拨到保留期之前
        let past = filetime::FileTime::from_unix_time(1_000, 0);
        filetime::set_file_times(&old, past, past).expect("改 mtime");

        remove_expired(dir.path());

        assert!(!old.exists(), "超期旧日志应被清理");
        assert!(fresh.exists(), "保留期内的日志不许动");
    }

    #[test]
    fn log_file_itself_is_never_removed() {
        let dir = tempfile::tempdir().expect("临时目录");
        let current = dir.path().join(LOG_FILE_NAME);
        std::fs::write(&current, "today").expect("写当日日志");
        let past = filetime::FileTime::from_unix_time(1_000, 0);
        filetime::set_file_times(&current, past, past).expect("改 mtime");

        remove_expired(dir.path());

        assert!(current.exists(), "当天日志本体永远保留");
    }
}
