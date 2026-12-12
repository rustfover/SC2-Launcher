//! 查询 GitHub Releases，挑出该装哪个版本。

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::update::Reporter;
use crate::update::mirror;
use crate::update::net::{self, NetworkSettings};
use crate::update::version;

/// 本项目的仓库坐标。
pub const REPO: &str = "rustfover/SC2-Launcher";

/// Releases API（列全部，因为要按版本号自己挑最大，不能信 `latest`）。
fn releases_api() -> String {
    format!("https://api.github.com/repos/{REPO}/releases?per_page=30")
}

/// 一个可下载的资产。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub size: u64,
    pub download_url: String,
    /// GitHub 给的 `sha256:` 摘要；没有就是 `None`。
    #[serde(default)]
    pub sha256: Option<String>,
}

/// 一次发行。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseInfo {
    /// 去掉 `v` 前缀的版本号。
    pub version: String,
    pub tag: String,
    pub published_at: String,
    pub html_url: String,
    pub notes: String,
    pub prerelease: bool,
    pub assets: Vec<ReleaseAsset>,
}

impl ReleaseInfo {
    /// 挑出适合当前平台的包：优先 `*-win64.zip`。
    pub fn platform_asset(&self) -> Option<&ReleaseAsset> {
        // **只认启动器那个包**。CLI 是给开发者的单独附件，也以 .zip 结尾；
        // 以前只按 "-win64.zip" 挑，CLI 排在列表前面时就会被当成更新包下下来 ——
        // 解包后拿 ruststar-cli.exe 顶替启动器，用户直接打不开（真事故，a9 踩过）。
        let launcher = |asset: &&ReleaseAsset| {
            asset.name.ends_with("-win64.zip") && !asset.name.contains("-cli")
        };
        self.assets.iter().find(launcher).or_else(|| {
            self.assets
                .iter()
                .find(|asset| asset.name.ends_with(".zip") && !asset.name.contains("-cli"))
        })
    }
}

/// 检查结果。
#[derive(Debug, Clone, Serialize)]
pub struct UpdateCheck {
    /// 当前版本。
    pub current: String,
    /// 找到的最新版本；一个都没找到就是 `None`。
    pub latest: Option<ReleaseInfo>,
    /// 有没有更新。
    pub available: bool,
    /// 走的是什么网络路径（直连 / 某个代理），界面要如实显示。
    pub via: Option<String>,
    /// 查不到时的原因，供界面提示。
    pub error: Option<String>,
}

/// GitHub 的 release 载荷（只取我们要的字段）。
#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

/// 只保留 `sha256:<64 hex>`。
fn parse_digest(digest: Option<&str>) -> Option<String> {
    let hex = digest?.trim().strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| hex.to_ascii_lowercase())
}

/// 把 GitHub 的载荷转成我们的模型。
fn to_release(dto: GhRelease) -> ReleaseInfo {
    ReleaseInfo {
        version: dto
            .tag_name
            .strip_prefix('v')
            .unwrap_or(&dto.tag_name)
            .to_string(),
        tag: dto.tag_name,
        published_at: dto.published_at.unwrap_or_default(),
        html_url: dto.html_url,
        notes: dto.body.unwrap_or_default(),
        prerelease: dto.prerelease,
        assets: dto
            .assets
            .into_iter()
            .filter(|asset| !asset.name.is_empty())
            .map(|asset| ReleaseAsset {
                sha256: parse_digest(asset.digest.as_deref()),
                name: asset.name,
                size: asset.size,
                download_url: asset.browser_download_url,
            })
            .collect(),
    }
}

/// 从列表里挑出**版本号最大**的那个。
///
/// 不能直接用 `/releases/latest`，也不能取列表第一个 —— GitHub 是按**创建时间**
/// 排序的，补发的旧版本会排在前面（参考实现踩过这个坑）。
/// 认不出预发行段的 tag 会被跳过（`compare` 返回 None 的不参与排序）。
pub fn pick_latest(releases: Vec<ReleaseInfo>, include_prerelease: bool) -> Option<ReleaseInfo> {
    releases
        .into_iter()
        .filter(|release| include_prerelease || !release.prerelease)
        .filter(|release| version::parse(&release.version).is_some())
        .reduce(
            |best, candidate| match version::compare(&candidate.version, &best.version) {
                Some(std::cmp::Ordering::Greater) => candidate,
                _ => best,
            },
        )
}

/// 一次检查失败时的返回（网络问题不算错误，包起来给界面显示就行）。
fn failed(current: &str, via: Option<String>, reason: String) -> UpdateCheck {
    UpdateCheck {
        current: current.to_string(),
        latest: None,
        available: false,
        via,
        error: Some(reason),
    }
}

/// 拉**任意仓库**的发行列表 —— 给可选工具用（比如 SC2Diff）。
///
/// 与 `check()` 一样的两条底线：网络失败不算错误（返回 `Err(说明)` 让界面显示
/// "检查失败"）；代理被限流时自动改直连重试一次。
pub fn releases_for(
    repo: &str,
    settings: &NetworkSettings,
    reporter: Reporter<'_>,
) -> std::result::Result<Vec<ReleaseInfo>, String> {
    let api = format!("https://api.github.com/repos/{repo}/releases?per_page=30");
    let proxy = net::detect_proxy(settings);

    let read =
        |proxy: &Option<net::DetectedProxy>| -> std::result::Result<String, net::HttpFailure> {
            let client = net::build_client(proxy.as_ref(), &user_agent()).map_err(|error| {
                net::HttpFailure {
                    message: error.to_string(),
                    rate_limited: false,
                }
            })?;
            net::get_text(&client, &api)
        };

    let body = match read(&proxy) {
        Ok(body) => body,
        Err(failure) if failure.rate_limited && proxy.is_some() => {
            reporter.say("代理被限流，改用直连重试…");
            read(&None).map_err(|error| error.message)?
        }
        Err(failure) => return Err(failure.message),
    };

    let parsed: Vec<GhRelease> =
        serde_json::from_str(&body).map_err(|error| format!("发行列表解析失败：{error}"))?;

    Ok(parsed
        .into_iter()
        .filter(|release| !release.draft)
        .map(to_release)
        .collect())
}

/// 拉一次发行列表。
fn fetch(
    proxy: &Option<net::DetectedProxy>,
    user_agent: &str,
) -> std::result::Result<String, net::HttpFailure> {
    let client =
        net::build_client(proxy.as_ref(), user_agent).map_err(|error| net::HttpFailure {
            message: error.to_string(),
            rate_limited: false,
        })?;
    net::get_text(&client, &releases_api())
}

/// 检查更新。
///
/// 两处刻意的设计：
///
/// 1. **网络失败不算错误** —— 包成 [`UpdateCheck::error`] 返回，界面显示"检查失败"就行，
///    不该因为一次网络抖动弹一堆红字。
/// 2. **代理被限流时自动改直连重试** —— GitHub 的 API 额度是按出口 IP 算的，
///    国内用的代理往往是共享 IP，额度早被别人用光（实测就差 403）。
///    直连用的是另一个 IP，多半还有额度，所以值得再试一次。
pub fn check(current: &str, settings: &NetworkSettings, reporter: Reporter<'_>) -> UpdateCheck {
    reporter.say(format!("开始检查更新（当前版本 {current}）"));

    let proxy = net::detect_proxy(settings);
    let via = proxy
        .as_ref()
        .map(|found| format!("{}（{}）", found.url, found.source));
    match &via {
        Some(via) => reporter.say(format!("网络：{via}")),
        None => reporter.say("网络：直连（没有检测到代理）"),
    }

    reporter.say("查询 GitHub Releases…");
    let body = match fetch(&proxy, &user_agent()) {
        Ok(body) => body,
        Err(failure) if failure.rate_limited && proxy.is_some() => {
            reporter.say(format!("代理被限流：{}", failure.message));
            reporter.say("改用直连重试…");
            match fetch(&None, &user_agent()) {
                Ok(body) => {
                    reporter.say("直连成功");
                    return parse_and_pick(
                        current,
                        &body,
                        Some("直连（代理被限流）".to_string()),
                        settings,
                        reporter,
                    );
                }
                Err(_) => {
                    reporter.say(format!("直连也失败了：{}", failure.message));
                    return failed(current, via, failure.message);
                }
            }
        }
        Err(failure) => {
            reporter.say(format!("查询失败：{}", failure.message));
            return failed(current, via, failure.message);
        }
    };

    parse_and_pick(current, &body, via, settings, reporter)
}

/// 解析响应并挑出版本。
fn parse_and_pick(
    current: &str,
    body: &str,
    via: Option<String>,
    settings: &NetworkSettings,
    reporter: Reporter<'_>,
) -> UpdateCheck {
    let parsed: Vec<GhRelease> = match serde_json::from_str(body) {
        Ok(parsed) => parsed,
        Err(error) => {
            reporter.say(format!("返回内容解析失败：{error}"));
            return failed(current, via, format!("GitHub 返回的内容解析失败：{error}"));
        }
    };

    let total = parsed.len();
    let latest = pick_latest(
        parsed
            .into_iter()
            .filter(|release| !release.draft)
            .map(to_release)
            .collect(),
        settings.receive_prerelease_updates,
    );

    reporter.say(format!(
        "读到 {total} 个发行版本（{}）",
        if settings.receive_prerelease_updates {
            "含预发行"
        } else {
            "不含预发行"
        }
    ));

    let available = latest
        .as_ref()
        .is_some_and(|release| version::is_newer(&release.version, current));

    match &latest {
        Some(release) if available => {
            reporter.say(format!(
                "发现新版本 {}（{}{}）",
                release.version,
                if release.prerelease {
                    "预发行，"
                } else {
                    ""
                },
                release.published_at.get(0..10).unwrap_or("")
            ));
            match release.platform_asset() {
                Some(asset) => reporter.say(format!(
                    "可下载：{}（{}）",
                    asset.name,
                    human_size(asset.size)
                )),
                None => reporter.say("这个发行版没有适合 Windows 的包"),
            }
        }
        Some(release) => reporter.say(format!(
            "已经是最新版本（仓库里最新是 {}）",
            release.version
        )),
        None => reporter.say("没有找到任何可用的发行版本"),
    }

    UpdateCheck {
        current: current.to_string(),
        latest,
        available,
        via,
        error: None,
    }
}

/// 把字节数说成人话。
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

/// 请求用的 User-Agent（GitHub API 要求带）。
pub fn user_agent() -> String {
    format!("SC2RustStar-Launcher/{}", env!("CARGO_PKG_VERSION"))
}

/// 下载更新包的候选 URL：GitHub 直连 + 镜像（如果开了加速）。
pub fn asset_urls(asset: &ReleaseAsset, settings: &NetworkSettings) -> Vec<String> {
    if !settings.use_mirrors || !mirror::is_github_url(&asset.download_url) {
        return vec![asset.download_url.clone()];
    }
    crate::update::mirror::build_mirror_urls(&asset.download_url, None)
}

/// 官方源的判定：下载地址的主机必须是 GitHub 官方域。
///
/// 只认裸域 `github.com` 与 release 资产实际落地的 `objects.githubusercontent.com`；
/// `github.com.evil.com` 这类前缀伪装、子域、镜像一律不算官方。
pub fn is_official_source(url: &str) -> bool {
    matches!(
        url_host(url).as_deref(),
        Some("github.com" | "objects.githubusercontent.com")
    )
}

/// 取 URL 的主机名（小写）。解析不出来就是 `None`。
fn url_host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = authority
        .split_once(':')
        .map_or(authority, |(host, _)| host);
    Some(host.to_ascii_lowercase())
}

/// 下载并校验的结果 —— 到底验没验过完整性，调用方必须显式拿到。
#[derive(Debug, Clone, Serialize)]
pub enum DownloadVerification {
    /// SHA-256 摘要校验通过。
    Verified(net::DownloadOutcome),
    /// 官方源没提供摘要，跳过了校验（降级路径：放行安装，界面要如实告知）。
    Unverified(net::DownloadOutcome),
}

/// 下载更新包并做完整性校验，返回「验过 / 没验过」的显式结果。
///
/// 两条硬规矩：
/// 1. **镜像等非官方源缺 SHA-256 摘要 → Err**，不进安装流程
///    （第三方源下歪了都没法发现）。
/// 2. **官方源缺摘要 → 降级**：返回 [`DownloadVerification::Unverified`]，
///    不拦流程，由界面如实提示「本次下载未经验证」。
pub fn download_checked(
    asset: &ReleaseAsset,
    settings: &NetworkSettings,
    destination: &std::path::Path,
    reporter: Reporter<'_>,
) -> Result<DownloadVerification> {
    let outcome = fetch_package(asset, settings, destination, reporter)?;

    // 有摘要才谈得上「校验 SHA-256」；没有就靠 verify_download 按来源分岔
    if asset.sha256.is_some() {
        reporter.say("校验 SHA-256…");
    }
    let result = verify_download(asset, outcome, destination);
    match &result {
        Ok(DownloadVerification::Verified(_)) => reporter.say("校验通过 ✓"),
        Ok(DownloadVerification::Unverified(_)) => {
            reporter.say("官方源未提供摘要，跳过校验（本次下载未经验证）");
        }
        Err(_) => {}
    }
    if let Err(Error::PackageRejected(_)) = &result {
        reporter.say("校验失败，文件已删除");
    }
    result
}

/// 下载更新包到指定路径（兼容入口：只返回下载本身的结果）。
///
/// 校验没过的 Err 照样返回；但「官方源缺摘要」的降级信号在这里被抹平成
/// 普通结果 —— 需要区分「验过 / 没验过」的调用方请改用 [`download_checked`]。
pub fn download(
    asset: &ReleaseAsset,
    settings: &NetworkSettings,
    destination: &std::path::Path,
    reporter: Reporter<'_>,
) -> Result<net::DownloadOutcome> {
    Ok(
        match download_checked(asset, settings, destination, reporter)? {
            DownloadVerification::Verified(outcome) | DownloadVerification::Unverified(outcome) => {
                outcome
            }
        },
    )
}

/// 竞速下载本体（不含校验）。
fn fetch_package(
    asset: &ReleaseAsset,
    settings: &NetworkSettings,
    destination: &std::path::Path,
    reporter: Reporter<'_>,
) -> Result<net::DownloadOutcome> {
    reporter.say(format!(
        "开始下载 {}（{}）",
        asset.name,
        human_size(asset.size)
    ));

    let proxy = net::detect_proxy(settings);
    let client = net::build_client(proxy.as_ref(), &user_agent())?;
    let urls = asset_urls(asset, settings);
    reporter.say(format!(
        "候选地址 {} 个（直连 + 镜像），并发竞速，谁先完成用谁",
        urls.len()
    ));

    let outcome = net::race_download(&client, &urls, destination, reporter)?;
    reporter.say(format!(
        "下载完成：{}，来自 {}",
        human_size(outcome.bytes),
        short_source(&outcome.url)
    ));
    Ok(outcome)
}

/// 完整性校验的核心判定（不打进度消息，方便单测）。
///
/// 有摘要就验：对不上删文件 + Err；没摘要按来源分岔 ——
/// 官方源降级返回 [`DownloadVerification::Unverified`]，
/// 非官方源（镜像）直接 Err，绝不放未验过的包进安装流程。
fn verify_download(
    asset: &ReleaseAsset,
    outcome: net::DownloadOutcome,
    destination: &std::path::Path,
) -> Result<DownloadVerification> {
    let Some(expected) = &asset.sha256 else {
        if is_official_source(&outcome.url) {
            return Ok(DownloadVerification::Unverified(outcome));
        }
        return Err(Error::UpdateUnverified(format!(
            "下载来自非官方源「{}」，且发行版未提供 SHA-256 摘要",
            short_source(&outcome.url)
        )));
    };

    let actual = sha256_file(destination)?;
    if !actual.eq_ignore_ascii_case(expected) {
        let _ = std::fs::remove_file(destination);
        return Err(Error::PackageRejected(format!(
            "校验失败：期望 {expected}，实际 {actual}。文件已删除，请重新下载"
        )));
    }
    Ok(DownloadVerification::Verified(outcome))
}

/// 把下载地址说短一点（镜像前缀很长，刷屏）。
fn short_source(url: &str) -> String {
    match url.split_once("https://") {
        Some((prefix, _)) if !prefix.is_empty() => {
            let host = prefix.trim_end_matches('/');
            format!("{host}（镜像）")
        }
        _ => "GitHub 直连".to_string(),
    }
}

/// 算文件的 SHA-256。
fn sha256_file(path: &std::path::Path) -> Result<String> {
    use sha2::{Digest, Sha256};

    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 128 * 1024];
    loop {
        let read = std::io::Read::read(&mut file, &mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str, size: u64) -> ReleaseAsset {
        ReleaseAsset {
            name: name.to_string(),
            size,
            download_url: format!("https://example.invalid/{name}"),
            sha256: None,
        }
    }

    #[test]
    fn the_cli_attachment_is_never_chosen() {
        // a9 真事故：CLI 附件也以 -win64.zip 结尾，排在前面时被当成更新包下下来，
        // 解包后拿 ruststar-cli.exe 顶替启动器 —— 用户直接打不开。
        let mut info = release("0.1.0a10", true);
        info.assets = vec![
            asset("SC2RustStar-Launcher-0.1.0a10-cli-win64.zip", 1),
            asset("SC2RustStar-Launcher-0.1.0a10-win64.zip", 2),
        ];
        assert_eq!(
            info.platform_asset().expect("应当挑到主包").name,
            "SC2RustStar-Launcher-0.1.0a10-win64.zip",
            "CLI 排在前面时也不许选它"
        );

        // 只有 CLI 时宁可不更新，也不能拿它顶替启动器
        let mut only_cli = release("0.1.0a10", true);
        only_cli.assets = vec![asset("SC2RustStar-Launcher-0.1.0a10-cli-win64.zip", 1)];
        assert!(
            only_cli.platform_asset().is_none(),
            "宁可不更新也不能装 CLI"
        );
    }

    fn release(version: &str, prerelease: bool) -> ReleaseInfo {
        ReleaseInfo {
            version: version.to_string(),
            tag: format!("v{version}"),
            published_at: String::new(),
            html_url: String::new(),
            notes: String::new(),
            prerelease,
            assets: Vec::new(),
        }
    }

    #[test]
    fn picks_the_highest_version_not_the_first() {
        // GitHub 按创建时间排序，补发的旧版本会排在前面
        let list = vec![
            release("0.1.0", false),
            release("0.3.0", false),
            release("0.2.0", false),
        ];
        assert_eq!(pick_latest(list, true).unwrap().version, "0.3.0");
    }

    #[test]
    fn prereleases_can_be_filtered_out() {
        let list = vec![release("0.2.0-alpha.1", true), release("0.1.0", false)];
        assert_eq!(pick_latest(list.clone(), false).unwrap().version, "0.1.0");
        assert_eq!(pick_latest(list, true).unwrap().version, "0.2.0-alpha.1");
    }

    #[test]
    fn skips_tags_that_cannot_be_parsed() {
        let list = vec![release("nightly", false), release("0.1.0", false)];
        assert_eq!(pick_latest(list, true).unwrap().version, "0.1.0");
    }

    #[test]
    fn none_when_nothing_usable() {
        assert!(pick_latest(vec![release("nightly", false)], true).is_none());
        assert!(pick_latest(Vec::new(), true).is_none());
    }

    #[test]
    fn prefers_the_win64_asset() {
        let mut info = release("0.2.0", false);
        info.assets = vec![
            ReleaseAsset {
                name: "source.zip".to_string(),
                size: 1,
                download_url: String::new(),
                sha256: None,
            },
            ReleaseAsset {
                name: "SC2RustStar-Launcher-0.2.0-win64.zip".to_string(),
                size: 2,
                download_url: String::new(),
                sha256: None,
            },
        ];
        assert_eq!(
            info.platform_asset().unwrap().name,
            "SC2RustStar-Launcher-0.2.0-win64.zip"
        );
    }

    #[test]
    fn digest_needs_the_sha256_prefix_and_64_hex() {
        let hex = "a".repeat(64);
        assert_eq!(parse_digest(Some(&format!("sha256:{hex}"))), Some(hex));
        assert_eq!(parse_digest(Some("md5:abc")), None);
        assert_eq!(parse_digest(Some("sha256:short")), None);
        assert_eq!(parse_digest(None), None);
    }

    #[test]
    fn mirrors_are_only_used_when_enabled() {
        let asset = ReleaseAsset {
            name: "a.zip".to_string(),
            size: 1,
            download_url: "https://github.com/o/r/releases/download/v1/a.zip".to_string(),
            sha256: None,
        };

        let with = NetworkSettings {
            use_mirrors: true,
            ..NetworkSettings::default()
        };
        assert!(asset_urls(&asset, &with).len() > 1);

        let without = NetworkSettings {
            use_mirrors: false,
            ..NetworkSettings::default()
        };
        assert_eq!(asset_urls(&asset, &without).len(), 1);
    }

    // ---- 下载完整性校验（verify_download 不碰网络，直接造文件测） ----

    /// 造一个带指定来源与摘要的更新包资产。
    fn asset_with(url: &str, sha256: Option<String>) -> ReleaseAsset {
        ReleaseAsset {
            name: "pkg.zip".to_string(),
            size: 10,
            download_url: url.to_string(),
            sha256,
        }
    }

    fn outcome(url: &str) -> net::DownloadOutcome {
        net::DownloadOutcome {
            url: url.to_string(),
            bytes: 10,
        }
    }

    /// 非官方源（镜像）缺摘要 → Err（UpdateUnverified），且错误文案带手动下载指引。
    #[test]
    fn mirror_without_digest_is_rejected() {
        let dir = tempfile::tempdir().expect("造临时目录");
        let file = dir.path().join("pkg.zip");
        std::fs::write(&file, b"payload").expect("写测试文件");

        let asset = asset_with(
            "https://gh.ddlc.top/https://github.com/o/r/releases/download/v1/pkg.zip",
            None,
        );
        let error = verify_download(&asset, outcome(&asset.download_url), &file)
            .expect_err("镜像缺摘要必须拒绝");

        assert!(
            matches!(error, Error::UpdateUnverified(_)),
            "要用专用错误变体：{error}"
        );
        assert!(
            error.to_string().contains("到 GitHub Releases 手动下载"),
            "错误文案要带手动下载指引：{error}"
        );
    }

    /// 摘要对不上 → 删除已下载的文件 + Err。
    #[test]
    fn digest_mismatch_deletes_the_file() {
        let dir = tempfile::tempdir().expect("造临时目录");
        let file = dir.path().join("pkg.zip");
        std::fs::write(&file, b"tampered").expect("写测试文件");

        let asset = asset_with(
            "https://github.com/o/r/releases/download/v1/pkg.zip",
            Some("0".repeat(64)),
        );
        let error = verify_download(&asset, outcome(&asset.download_url), &file)
            .expect_err("摘要对不上必须拒绝");

        assert!(matches!(error, Error::PackageRejected(_)), "{error}");
        assert!(!file.exists(), "校验失败必须把下载的文件删掉");
    }

    /// 摘要一致 → Verified，文件不动。
    #[test]
    fn matching_digest_passes() {
        let dir = tempfile::tempdir().expect("造临时目录");
        let file = dir.path().join("pkg.zip");
        std::fs::write(&file, b"payload").expect("写测试文件");
        let expected = sha256_file(&file).expect("算摘要");

        let asset = asset_with(
            "https://github.com/o/r/releases/download/v1/pkg.zip",
            Some(expected),
        );
        let verified =
            verify_download(&asset, outcome(&asset.download_url), &file).expect("摘要一致应通过");

        assert!(
            matches!(verified, DownloadVerification::Verified(_)),
            "要返回 Verified：{verified:?}"
        );
        assert!(file.exists(), "校验通过不许动文件");
    }

    /// 官方源缺摘要 → Unverified 降级变体（只断言返回值，不报错）。
    #[test]
    fn official_source_without_digest_downgrades() {
        let dir = tempfile::tempdir().expect("造临时目录");
        let file = dir.path().join("pkg.zip");
        std::fs::write(&file, b"payload").expect("写测试文件");

        let asset = asset_with("https://github.com/o/r/releases/download/v1/pkg.zip", None);
        let verified = verify_download(&asset, outcome(&asset.download_url), &file)
            .expect("官方源缺摘要只降级，不报错");

        assert!(
            matches!(verified, DownloadVerification::Unverified(_)),
            "要返回 Unverified：{verified:?}"
        );
        assert!(file.exists(), "降级放行不许动文件");
    }

    /// 官方域判定只认裸域：前缀伪装、子域、镜像、raw 域都不算官方。
    #[test]
    fn official_domains_are_recognised_exactly() {
        assert!(is_official_source(
            "https://github.com/o/r/releases/download/v1/a.zip"
        ));
        assert!(is_official_source(
            "https://objects.githubusercontent.com/x?y=1"
        ));
        assert!(is_official_source("HTTPS://GITHUB.COM/o/r/a.zip"));

        assert!(
            !is_official_source("https://github.com.evil.com/a.zip"),
            "前缀伪装不算官方"
        );
        assert!(!is_official_source("https://evil-github.com/a.zip"));
        assert!(
            !is_official_source("https://gh.ddlc.top/https://github.com/o/r/a.zip"),
            "镜像包着 GitHub 地址也不算官方"
        );
        assert!(
            !is_official_source("https://raw.githubusercontent.com/a/b/x"),
            "raw 域不在官方源清单里"
        );
        assert!(!is_official_source("https://example.com/a.zip"));
    }
}
