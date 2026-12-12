//! 落地更新：下载 -> 解开 -> 生成替换脚本 -> 由调用方退出程序。
//!
//! # 为什么要脚本
//!
//! Windows 上**不能覆盖正在运行的 exe**。所以流程是：把新 exe 先放好，
//! 写一个 `.cmd`，它等主程序退出后重试拷贝、再启动新版本，最后删掉自己。
//! 这是绿色版软件的标准做法，也避免了往系统里装任何东西。

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{Error, Result};
use crate::update::Reporter;
use crate::update::check::{self, DownloadVerification, ReleaseAsset};
use crate::update::net::NetworkSettings;

/// 下载并解开好的更新，等用户点头就能换上去。
#[derive(Debug, Clone, Serialize)]
pub struct Staged {
    /// 新版本号。
    pub version: String,
    /// 更新包本体（留在数据根 `temp/` 下；启动时清空）。
    pub archive: PathBuf,
    /// 解开后的目录。
    pub root: PathBuf,
    /// 解出来的新 exe。
    pub executable: PathBuf,
    /// 包里的其它文件（说明文档之类）。
    pub extras: Vec<PathBuf>,
    /// 实际用的下载地址（镜像还是直连）。
    pub url: String,
    pub bytes: u64,
    /// 下载完整性到底验没验过：有摘要验过是 `Verified`，
    /// 官方源缺摘要放行的是 `Unverified`（界面要如实告知「本次下载未经验证」）。
    pub verification: DownloadVerification,
}

/// 更新暂存目录：`<data>/temp/updates`。
pub fn updates_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("temp").join("updates")
}

/// 下载一个发行包并解开，返回待安装的东西（兼容入口）。
///
/// 完整性校验的「验过 / 没验过」信号在这里被原样带进 [`Staged::verification`]；
/// 需要区分的调用方直接用 [`stage_checked`]，签名完全一样。
pub fn stage(
    asset: &ReleaseAsset,
    settings: &NetworkSettings,
    data_dir: &Path,
    version: &str,
    reporter: Reporter<'_>,
) -> Result<Staged> {
    stage_checked(asset, settings, data_dir, version, reporter)
}

/// 下载一个发行包并解开，返回待安装的东西，**显式带上完整性校验结果**。
///
/// `version` 只用来给目录命名；解压完会**从包里找出真正的 exe**，
/// 因为 release 里那个 exe 叫 `SC2RustStar Launcher.exe`，
/// 而用户机器上可能是任意名字（甚至被改过名），不能写死。
pub fn stage_checked(
    asset: &ReleaseAsset,
    settings: &NetworkSettings,
    data_dir: &Path,
    version: &str,
    reporter: Reporter<'_>,
) -> Result<Staged> {
    stage_with(
        asset,
        settings,
        data_dir,
        version,
        reporter,
        |asset, settings, destination, reporter| {
            check::download_checked(asset, settings, destination, reporter)
        },
    )
}

/// 暂存的本体。下载步骤通过闭包注入：正式路径走竞速下载，测试用假的，
/// 不碰网络就能把「降级信号要一路带进 Staged」这件事钉死。
fn stage_with(
    asset: &ReleaseAsset,
    settings: &NetworkSettings,
    data_dir: &Path,
    version: &str,
    reporter: Reporter<'_>,
    download: impl Fn(
        &ReleaseAsset,
        &NetworkSettings,
        &Path,
        Reporter<'_>,
    ) -> Result<DownloadVerification>,
) -> Result<Staged> {
    let root = updates_dir(data_dir).join("staging");
    if root.exists() {
        std::fs::remove_dir_all(&root)?;
    }
    std::fs::create_dir_all(&root)?;

    // 下载 / 解包任何一步失败都删掉半成品；成功才让它留到安装。
    let mut guard = StagingGuard {
        root: root.clone(),
        keep: false,
    };

    let archive = root.join("package.zip");
    let verification = download(asset, settings, &archive, reporter)?;
    // url / bytes 在两个变体里都有，取出来给 Staged 的既有字段
    let (url, bytes) = match &verification {
        DownloadVerification::Verified(outcome) | DownloadVerification::Unverified(outcome) => {
            (outcome.url.clone(), outcome.bytes)
        }
    };

    reporter.say(format!("解开更新包到 {}", root.display()));
    let (executable, extras) = unpack_payload(&archive, &root.join("unpacked"))?;
    reporter.say(format!("准备就绪：{}", executable.display()));
    reporter.say(format!("包内还有 {} 个附带文件会一起更新", extras.len()));

    guard.keep = true;
    Ok(Staged {
        version: version.to_string(),
        archive,
        root: root.clone(),
        executable,
        extras,
        url,
        bytes,
        verification,
    })
}

/// 暂存目录的守卫：失败时删掉半成品。
struct StagingGuard {
    root: PathBuf,
    keep: bool,
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

fn unpack_payload(archive: &Path, unpacked: &Path) -> Result<(PathBuf, Vec<PathBuf>)> {
    std::fs::create_dir_all(unpacked)?;
    crate::archive::extract(archive, unpacked, None)?;
    find_payload(unpacked)
}

/// 在解开的目录里找 exe 与其它要一起换掉的文件。
///
/// 只在**顶层**找，兼容只有 exe 或附带文档的平铺更新包。
fn find_payload(root: &Path) -> Result<(PathBuf, Vec<PathBuf>)> {
    let mut executable: Option<PathBuf> = None;
    let mut extras: Vec<PathBuf> = Vec::new();

    for entry in std::fs::read_dir(root)?.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_exe = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"));
        // CLI 不是启动器：拿它顶替会把启动器换成一个命令行工具（a9 真事故）。
        let is_cli = path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.to_ascii_lowercase().contains("cli"));
        if is_exe && !is_cli && executable.is_none() {
            executable = Some(path);
        } else {
            extras.push(path);
        }
    }

    let executable = executable.ok_or_else(|| {
        Error::PackageRejected("更新包中未找到可执行文件，可能下载了错误的包".to_string())
    })?;

    Ok((executable, extras))
}

/// 生成并启动替换脚本，返回脚本路径。
///
/// 调用方拿到返回值后**应当立刻退出程序** —— 脚本在等我们让出 exe 的文件锁。
pub fn apply(
    staged: &Staged,
    current_exe: &Path,
    data_dir: &Path,
    reporter: Reporter<'_>,
) -> Result<PathBuf> {
    let script = updates_dir(data_dir).join("apply-update.cmd");
    let content = build_script(staged, current_exe)?;
    std::fs::write(&script, content)?;
    reporter.say(format!("已生成替换脚本 {}", script.display()));
    reporter.say("启动器即将退出，由脚本完成替换并重启");

    // 用 cmd /c 起一个独立进程：主程序退出后它继续跑
    let mut command = std::process::Command::new("cmd");
    // 它要弹黑框跑脚本，但那个框跳出来又关掉，观感很差
    crate::platform::hide_console(&mut command);
    command
        .arg("/c")
        .arg(&script)
        .current_dir(updates_dir(data_dir))
        .spawn()
        .map_err(|error| Error::Io(std::io::Error::other(format!("启动替换脚本失败：{error}"))))?;

    Ok(script)
}

/// 生成替换脚本的内容。
fn build_script(staged: &Staged, current_exe: &Path) -> Result<String> {
    let install_dir = current_exe
        .parent()
        .ok_or_else(|| Error::PackageRejected("拿不到程序所在目录".to_string()))?;

    let mut lines = vec![
        "@echo off".to_string(),
        "chcp 65001 >nul".to_string(),
        "rem 由 SC2RustStar Launcher 的自动更新生成；跑完会把自己删掉".to_string(),
        String::new(),
        format!("set \"SRC={}\"", staged.executable.display()),
        format!("set \"DST={}\"", current_exe.display()),
        String::new(),
        "rem 等主程序把 exe 的文件锁放掉；最多重试 30 次".to_string(),
        "set /a tries=0".to_string(),
        ":retry".to_string(),
        "copy /y \"%SRC%\" \"%DST%\" >nul 2>&1".to_string(),
        "if not errorlevel 1 goto copied".to_string(),
        "set /a tries+=1".to_string(),
        "if %tries% geq 30 goto failed".to_string(),
        "timeout /t 1 /nobreak >nul".to_string(),
        "goto retry".to_string(),
        String::new(),
        ":copied".to_string(),
    ];

    // 同步更新包附带的文档等文件。
    for extra in &staged.extras {
        if let Some(name) = extra.file_name() {
            lines.push(format!(
                "copy /y \"{}\" \"{}\" >nul 2>&1",
                extra.display(),
                install_dir.join(name).display()
            ));
        }
    }

    lines.extend([
        format!("start \"\" \"{}\"", current_exe.display()),
        ":failed".to_string(),
        "rem 清理：更新包与脚本自己".to_string(),
        format!("rmdir /s /q \"{}\" >nul 2>&1", staged.root.display()),
        "del \"%~f0\"".to_string(),
        String::new(),
    ]);

    Ok(lines.join("\r\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unfinished_staging_dir_is_removed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let keep = dir.path().join("keep");
        let gone = dir.path().join("gone");
        std::fs::create_dir_all(&keep).expect("mkdir");
        std::fs::create_dir_all(&gone).expect("mkdir");
        std::fs::write(gone.join("package.zip"), b"partial").expect("write");

        let mut kept = StagingGuard {
            root: keep.clone(),
            keep: false,
        };
        kept.keep = true;
        drop(kept);
        assert!(keep.exists(), "成功时暂存要留着");

        drop(StagingGuard {
            root: gone.clone(),
            keep: false,
        });
        assert!(!gone.exists(), "失败时半成品要删掉");
    }

    #[test]
    fn script_waits_retries_and_restarts() {
        let staged = Staged {
            version: "0.2.0".to_string(),
            archive: PathBuf::from(r"C:\data\updates\0.2.0\package.zip"),
            root: PathBuf::from(r"C:\data\updates\0.2.0"),
            executable: PathBuf::from(r"C:\data\updates\0.2.0\unpacked\SC2RustStar Launcher.exe"),
            extras: vec![PathBuf::from(
                r"C:\data\updates\0.2.0\unpacked\使用说明.txt",
            )],
            url: "https://github.com/x".to_string(),
            bytes: 1024,
            verification: DownloadVerification::Verified(crate::update::net::DownloadOutcome {
                url: "https://github.com/x".to_string(),
                bytes: 1024,
            }),
        };

        let script = build_script(
            &staged,
            Path::new(r"C:\Game\Launcher\ruststar-launcher.exe"),
        )
        .expect("应当能生成");

        // 必须重试——主程序退出前 exe 是锁着的
        assert!(script.contains(":retry"));
        assert!(script.contains("copy /y"));
        assert!(script.contains("goto retry"));
        // 换完要自己启动回来
        assert!(script.contains("start \"\""));
        assert!(script.contains(r"C:\Game\Launcher\ruststar-launcher.exe"));
        // 说明文档一起换
        assert!(script.contains("使用说明.txt"));
        // 收尾清理
        assert!(script.contains("del \"%~f0\""));
    }

    #[test]
    fn payload_search_stays_on_the_top_level() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("SC2RustStar Launcher.exe"), b"MZ").expect("write");
        std::fs::create_dir_all(dir.path().join("data/campaigns")).expect("mkdir");
        std::fs::write(dir.path().join("data/campaigns/x.txt"), b"x").expect("write");

        let (exe, extras) = find_payload(dir.path()).expect("只有 exe 也能更新");
        assert!(exe.ends_with("SC2RustStar Launcher.exe"));
        assert!(extras.is_empty(), "data/ 里的东西不该被当成要替换的负载");

        std::fs::write(dir.path().join("使用说明.txt"), b"hi").expect("write");
        let (_, extras) = find_payload(dir.path()).expect("兼容带说明的旧包");
        assert_eq!(extras.len(), 1);
        assert!(extras[0].ends_with("使用说明.txt"));

        std::fs::write(dir.path().join("metadata.md"), b"metadata").expect("write");
        let (_, extras) = find_payload(dir.path()).expect("兼容新版附带的元数据约定");
        assert!(extras.iter().any(|path| path.ends_with("metadata.md")));
    }

    #[test]
    fn release_metadata_is_staged_and_replaced_before_restart() {
        use std::fs;
        use std::io::Write;

        let dir = tempfile::tempdir().expect("tempdir");
        let staging = dir.path().join("staging");
        let install = dir.path().join("installed launcher");
        fs::create_dir(&staging).expect("create staging");
        fs::create_dir(&install).expect("create install directory");
        let archive = staging.join("package.zip");
        let metadata = b"# Updated package metadata\n";
        // ZIP names match release.yml. On Windows, use a short-lived system executable
        // so the real copy/restart script can run without launching the GUI.
        #[cfg(windows)]
        let launcher = fs::read(
            PathBuf::from(std::env::var_os("SystemRoot").expect("Windows system root"))
                .join("System32/whoami.exe"),
        )
        .expect("read test executable");
        #[cfg(not(windows))]
        let launcher = b"MZ".to_vec();
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).expect("create archive"));
        for (name, bytes) in [
            ("SC2RustStar-Launcher.exe", launcher.as_slice()),
            ("metadata.md", metadata.as_slice()),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .expect("start file");
            zip.write_all(bytes).expect("write file");
        }
        zip.finish().expect("finish archive");

        let unpacked = staging.join("unpacked");
        let (executable, extras) = unpack_payload(&archive, &unpacked).expect("stage release ZIP");
        assert_eq!(executable, unpacked.join("SC2RustStar-Launcher.exe"));
        let staged_metadata = unpacked.join("metadata.md");
        assert_eq!(extras.as_slice(), std::slice::from_ref(&staged_metadata));
        assert_eq!(fs::read(&staged_metadata).expect("read staging"), metadata);
        let installed_metadata = install.join("metadata.md");
        fs::write(&installed_metadata, b"old metadata").expect("write old guide");
        let current_exe = install.join("renamed-launcher.exe");
        fs::write(&current_exe, b"old launcher").expect("write old launcher");
        let staged = Staged {
            version: "0.2.0".into(),
            bytes: fs::metadata(&archive).expect("package metadata").len(),
            archive,
            root: staging,
            executable,
            extras,
            url: String::new(),
            verification: DownloadVerification::Verified(crate::update::net::DownloadOutcome {
                url: String::new(),
                bytes: 0,
            }),
        };
        let script = build_script(&staged, &current_exe).expect("build replacement script");
        let copy = format!(
            "copy /y \"{}\" \"{}\" >nul 2>&1",
            staged_metadata.display(),
            installed_metadata.display()
        );
        let copy_at = script.find(&copy).expect("overwrite installed metadata.md");
        assert!(script.find(":copied\r\n").expect("copied label") < copy_at);
        assert!(copy_at < script.find("start \"\"").expect("restart"));

        #[cfg(windows)]
        {
            let script_path = dir.path().join("apply-update.cmd");
            fs::write(&script_path, script).expect("write replacement script");
            std::process::Command::new("cmd")
                .args(["/d", "/c", "apply-update.cmd"])
                .current_dir(dir.path())
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .expect("execute replacement script");
            assert_eq!(fs::read(installed_metadata).expect("read guide"), metadata);
            assert_eq!(fs::read(current_exe).expect("read launcher"), launcher);
        }
    }

    #[test]
    fn missing_exe_is_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("readme.txt"), b"hi").expect("write");
        assert!(find_payload(dir.path()).is_err());
    }

    #[test]
    fn rejects_zip_slip() {
        use std::io::Write;

        let dir = tempfile::tempdir().expect("tempdir");
        let archive = dir.path().join("evil.zip");
        {
            let file = std::fs::File::create(&archive).expect("create");
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("../escaped.txt", options).expect("start");
            zip.write_all(b"boom").expect("write");
            zip.finish().expect("finish");
        }

        let out = dir.path().join("out");
        std::fs::create_dir_all(&out).expect("mkdir");
        // 越界条目在列清单那一步就整体拒绝（见 crate::archive）
        assert!(
            crate::archive::extract(&archive, &out, None).is_err(),
            "越界条目必须整体拒绝"
        );
        assert!(!dir.path().join("escaped.txt").exists());
    }

    #[test]
    fn a_package_with_only_the_cli_is_rejected() {
        // 真事故：更新包里只有 ruststar-cli.exe 时，它会被当成新启动器。
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("ruststar-cli.exe"), b"stub").expect("write");
        let outcome = find_payload(dir.path());
        assert!(outcome.is_err(), "只有 CLI 的包必须拒绝，不能当成启动器");
    }

    // ---- stage_checked 的降级信号透传（假下载闭包，不碰网络） ----

    /// 造一个能解包出启动器 exe 的假更新包。
    fn fake_package(dir: &std::path::Path) -> PathBuf {
        use std::io::Write;

        let path = dir.join("package.zip");
        let mut zip =
            zip::ZipWriter::new(std::fs::File::create(&path).expect("create fake package"));
        zip.start_file(
            "SC2RustStar Launcher.exe",
            zip::write::SimpleFileOptions::default(),
        )
        .expect("start file");
        zip.write_all(b"MZ-fake-launcher").expect("write exe");
        zip.finish().expect("finish archive");
        path
    }

    fn asset_stub(url: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: "app.zip".to_string(),
            size: 100,
            download_url: url.to_string(),
            sha256: None,
        }
    }

    /// 官方源缺摘要 → Unverified 一路透传进 Staged.verification，url/bytes 不丢。
    #[test]
    fn official_source_without_digest_lands_as_unverified() {
        let dir = tempfile::tempdir().expect("tempdir");
        let package = fake_package(dir.path());

        let staged = stage_with(
            &asset_stub("https://github.com/o/r/releases/download/v1/app.zip"),
            &NetworkSettings::default(),
            dir.path(),
            "0.2.0",
            Reporter::silent(),
            move |_asset, _settings, destination, _reporter| {
                std::fs::copy(&package, destination).expect("假下载：把包放到目标位置");
                Ok(DownloadVerification::Unverified(
                    crate::update::net::DownloadOutcome {
                        url: "https://github.com/o/r/releases/download/v1/app.zip".to_string(),
                        bytes: 100,
                    },
                ))
            },
        )
        .expect("官方源缺摘要应当降级放行");

        assert!(
            matches!(staged.verification, DownloadVerification::Unverified(_)),
            "降级信号必须透传进 Staged：{:?}",
            staged.verification
        );
        assert_eq!(
            staged.url,
            "https://github.com/o/r/releases/download/v1/app.zip"
        );
        assert_eq!(staged.bytes, 100);
        assert!(staged.executable.exists(), "解包出的 exe 要在");
    }

    /// 校验通过的包 → Verified 原样透传。
    #[test]
    fn verified_download_lands_as_verified() {
        let dir = tempfile::tempdir().expect("tempdir");
        let package = fake_package(dir.path());

        let staged = stage_with(
            &asset_stub("https://gh.ddlc.top/https://github.com/o/r/app.zip"),
            &NetworkSettings::default(),
            dir.path(),
            "0.2.0",
            Reporter::silent(),
            move |_asset, _settings, destination, _reporter| {
                std::fs::copy(&package, destination).expect("假下载：把包放到目标位置");
                Ok(DownloadVerification::Verified(
                    crate::update::net::DownloadOutcome {
                        url: "https://gh.ddlc.top/https://github.com/o/r/app.zip".to_string(),
                        bytes: 100,
                    },
                ))
            },
        )
        .expect("校验通过应当正常暂存");

        assert!(matches!(
            staged.verification,
            DownloadVerification::Verified(_)
        ));
    }

    /// 下载失败 → Err，且半成品暂存目录被清掉。
    #[test]
    fn download_failure_cleans_the_staging_dir() {
        let dir = tempfile::tempdir().expect("tempdir");

        let result = stage_with(
            &asset_stub("https://github.com/o/r/releases/download/v1/app.zip"),
            &NetworkSettings::default(),
            dir.path(),
            "0.2.0",
            Reporter::silent(),
            |_asset, _settings, _destination, _reporter| {
                Err(Error::PackageRejected("假下载失败".to_string()))
            },
        );

        assert!(result.is_err(), "下载失败必须报错");
        assert!(
            !dir.path().join("staging").exists(),
            "失败的半成品暂存目录要清掉"
        );
    }
}
