//! 检查更新。新版本放在 GitHub 的发布页，和 Electron 版用同一份说明文件（latest.yml），所以两边能互相接上
use crate::core::tongue::tr;
use crate::tf;
use base64::Engine;
use futures_util::StreamExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

pub const HERE: &str = env!("CARGO_PKG_VERSION");
const HOME: &str = "https://github.com/tabidachinokaze/music-party/releases";
const FEED: &str = if cfg!(windows) { "latest.yml" } else { "latest-linux.yml" };
/// 安装包不会这么大，超过就是出错了
const MOST: u64 = 300 << 20;
/// 更新内容，和安装包放在一起发布
const NOTES: &str = "RELEASE-NOTES.md";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    file: String,
    sha512: String,
    size: u64,
    /// 更新内容，没有取到就是空的
    pub notes: String,
}
impl Release {
    pub fn size(&self) -> u64 {
        self.size
    }
    pub fn page(&self) -> String {
        format!("{HOME}/tag/v{}", self.version)
    }
}

/// 只认“数字.数字.数字”，测试版不提示
fn parts(v: &str) -> Option<[u32; 3]> {
    let mut p = v.trim_start_matches('v').split('.').map(|n| n.parse().ok());
    let out = [p.next()??, p.next()??, p.next()??];
    p.next().is_none().then_some(out)
}
fn newer(v: &str, than: &str) -> bool {
    matches!((parts(v), parts(than)), (Some(a), Some(b)) if a > b)
}

/// 说明文件只有这几行会用到，不为它带一个 YAML 库
fn read(text: &str) -> Option<Release> {
    let val = |k: &str| text.lines().find_map(|l| l.trim_start_matches("  - ").trim().strip_prefix(k)?.strip_prefix(':').map(|v| v.trim().trim_matches(['\'', '"']).to_string()));
    let r = Release { version: val("version")?, file: val("url")?, sha512: val("sha512")?, size: val("size")?.parse().ok()?, notes: String::new() };
    // 文件名要拼进地址和本机路径，不能带目录
    let plain = r.file.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) && !r.file.starts_with('.');
    (plain && parts(&r.version).is_some() && (1..=MOST).contains(&r.size)).then_some(r)
}

fn home() -> String {
    // 核对时换成本机的假发布页，正式版没有这个口子
    #[cfg(any(debug_assertions, feature = "shot"))]
    if let Ok(u) = std::env::var("MP_UPDATE") {
        return u;
    }
    HOME.into()
}

fn http() -> Result<reqwest::Client, String> {
    let b = reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(30)).user_agent("music-party");
    // GitHub 常要走代理才连得上，跟随系统里设好的；只有检查更新这样做
    #[cfg(windows)]
    let b = match proxy().and_then(|p| reqwest::Proxy::all(p).ok()) {
        Some(p) => b.proxy(p.no_proxy(reqwest::NoProxy::from_string("localhost,127.0.0.1"))),
        None => b,
    };
    b.build().map_err(|_| tr("网络没有准备好，请稍后再试").into())
}
#[cfg(windows)]
fn proxy() -> Option<String> {
    use super::outside::{USER, first_byte, read};
    const AT: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    (first_byte(AT, "ProxyEnable")? == 1).then_some(())?;
    pick_proxy(&read(USER, AT, "ProxyServer")?.0)
}
/// 可能是 `主机:端口`，也可能按协议分开写
#[cfg(any(windows, test))]
fn pick_proxy(s: &str) -> Option<String> {
    let of = |k: &str| s.split(';').find_map(|p| p.trim().strip_prefix(k)).map(String::from);
    let at = if s.contains('=') { of("https=").or_else(|| of("http="))? } else { s.trim().to_string() };
    (!at.is_empty()).then(|| if at.contains("://") { at } else { format!("http://{at}") })
}

/// 有新版本就返回它。要在 tokio 里跑
pub async fn look() -> Result<Option<Release>, String> {
    let gone = |_| tr("没有连上 GitHub，请稍后再试").to_string();
    let r = http()?.get(format!("{}/latest/download/{FEED}", home())).send().await.map_err(gone)?.error_for_status().map_err(gone)?;
    let mut r = read(&r.text().await.map_err(gone)?).ok_or_else(|| tr("没有看懂新版本的说明").to_string())?;
    if !newer(&r.version, HERE) { return Ok(None) }
    // 取不到也不耽误更新
    r.notes = tokio::time::timeout(Duration::from_secs(20), notes(&r.version)).await.ok().flatten().unwrap_or_default();
    Ok(Some(r))
}
async fn notes(version: &str) -> Option<String> {
    let r = http().ok()?.get(format!("{}/download/v{version}/{NOTES}", home())).send().await.ok()?.error_for_status().ok()?;
    let mut body = r.bytes_stream();
    let mut all = vec![];
    while let Some(b) = body.next().await {
        all.extend_from_slice(&b.ok()?);
        // 更新内容不会这么长
        if all.len() > 64 << 10 { return None }
    }
    String::from_utf8(all).ok()
}

pub fn tidy() {
    let _ = std::fs::remove_dir_all(super::account::data_dir().join("update"));
}
/// 下载并核对，返回本机上的文件。`done` 随时记下已经取到多少
pub async fn fetch(r: Release, done: &AtomicU64) -> Result<PathBuf, String> {
    let dir = super::account::data_dir().join("update");
    let disk = |_| tr("新版本存不下来，请看看磁盘空间").to_string();
    // 上次留下的不再要了
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(disk)?;
    let to = dir.join(&r.file);
    let part = dir.join("part");
    take(&format!("{}/download/v{}/{}", home(), r.version, r.file), &r, &part, done).await.inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })?;
    std::fs::rename(&part, &to).map_err(disk)?;
    Ok(to)
}
async fn take(url: &str, r: &Release, part: &Path, done: &AtomicU64) -> Result<(), String> {
    use std::io::Write;
    let cut = |_| tr("下载断了，请再试一次").to_string();
    let bad = || tr("下载的文件和发布的不一样，没有安装").to_string();
    let mut f = std::fs::File::create(part).map_err(|_| tr("新版本存不下来，请看看磁盘空间").to_string())?;
    let mut sum = ring::digest::Context::new(&ring::digest::SHA512);
    let mut body = http()?.get(url).send().await.map_err(cut)?.error_for_status().map_err(cut)?.bytes_stream();
    let mut n = 0;
    while let Some(b) = body.next().await {
        let b = b.map_err(cut)?;
        n += b.len() as u64;
        if n > r.size { return Err(bad()) }
        sum.update(&b);
        f.write_all(&b).map_err(|_| tr("新版本存不下来，请看看磁盘空间").to_string())?;
        done.store(n, Relaxed)
    }
    f.sync_all().ok();
    let sum = base64::engine::general_purpose::STANDARD.encode(sum.finish());
    if n == r.size && sum == r.sha512 { Ok(()) } else { Err(bad()) }
}

/// 能不能自己换上新版本。核对时用的假发布页也算能，只为看界面
pub fn able() -> bool {
    home() != HOME || placed()
}
/// 是不是装好的。直接从别处打开的（比如自己编译的）只能去发布页下载
#[cfg(windows)]
fn placed() -> bool {
    use super::outside::{USER, read};
    const AT: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{6D1C7E52-3B0B-4C0E-9B7E-5A1D0F6C2E94}_is1";
    let Some((dir, _)) = read(USER, AT, "InstallLocation") else { return false };
    let me = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.to_string_lossy().to_lowercase()));
    me.is_some_and(|m| m == dir.trim_end_matches('\\').to_lowercase())
}
#[cfg(not(windows))]
fn placed() -> bool {
    std::env::var_os("APPIMAGE").is_some_and(|p| Path::new(&p).is_file())
}

/// 换上新版本并重新打开。成功后本程序要马上退出，安装程序在等
#[cfg(windows)]
pub fn install(file: &Path) -> Result<(), String> {
    // 不带 /LANG：安装程序沿用上次的语言，桌面和开始菜单里的名字就不会变
    std::process::Command::new(file).args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH=1"]).spawn().map(drop).map_err(|e| tf!("安装程序没有打开：{}", e))
}
#[cfg(not(windows))]
pub fn install(file: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let bad = |e: std::io::Error| tf!("安装程序没有打开：{}", e);
    let me = PathBuf::from(std::env::var_os("APPIMAGE").ok_or_else(|| tr("请到发布页下载新版本").to_string())?);
    // 先放到旁边再改名，换到一半断电也还有一个能用的
    let near = me.with_extension("new");
    std::fs::copy(file, &near).map_err(bad)?;
    std::fs::set_permissions(&near, std::fs::Permissions::from_mode(0o755)).map_err(bad)?;
    std::fs::rename(&near, &me).map_err(bad)?;
    let _ = std::fs::remove_file(file);
    // 等这一个退干净再开，不然会被当成重复打开
    std::process::Command::new("sh").args(["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec \"$0\"", &me.to_string_lossy(), &std::process::id().to_string()]).spawn().map(drop).map_err(bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    const YML: &str = "version: 1.0.1\nfiles:\n  - url: music-party-1.0.1-win-x64.exe\n    sha512: SUM\n    size: 5\npath: music-party-1.0.1-win-x64.exe\nsha512: SUM\nreleaseDate: '2026-11-25T10:23:33.415Z'\n";

    #[test]
    fn reads_the_feed() {
        let r = read(YML).unwrap();
        assert_eq!((r.version.as_str(), r.file.as_str(), r.sha512.as_str(), r.size), ("1.0.1", "music-party-1.0.1-win-x64.exe", "SUM", 5));
        assert_eq!(read(&YML.replace('\n', "\r\n")), Some(r));
        // 文件名带目录、版本号不对、大得离谱的都不要
        for (a, b) in [("music-party-1.0.1-win-x64.exe", "../x.exe"), ("music-party-1.0.1-win-x64.exe", "a\\b.exe"), ("version: 1.0.1", "version: 1.0.1-beta.1"), ("size: 5", "size: 99999999999")] {
            assert_eq!(read(&YML.replace(a, b)), None, "{b}");
        }
        assert_eq!(read("Not Found"), None);
    }
    #[test]
    fn knows_which_is_newer() {
        assert!(newer("1.0.1", "1.0.0") && newer("1.10.0", "1.9.9") && newer("v2.0.0", "1.99.0"));
        assert!(!newer("1.0.0", "1.0.0") && !newer("0.13.1", "1.0.0") && !newer("1.1.0-beta", "1.0.0"));
        // 本机的版本号要能比，Electron 版也要认得出这个更新
        assert!(newer(HERE, "0.13.1"));
    }
    #[test]
    fn follows_the_system_proxy() {
        let p = |s| pick_proxy(s);
        assert_eq!(p("127.0.0.1:7890").as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(p("http=a:1;https=b:2").as_deref(), Some("http://b:2"));
        assert_eq!((p("socks=a:1"), p("")), (None, None));
    }
    /// 假发布页：对的收下，内容变了、长短不对、断掉的都不留
    #[test]
    fn keeps_only_what_was_published() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}/x", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                use std::io::{Read, Write};
                let mut s = s;
                let _ = s.read(&mut [0; 2048]);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello");
            }
        });
        let sum = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(ring::digest::digest(&ring::digest::SHA512, b));
        let part = std::env::temp_dir().join(format!("mp-update-{}", std::process::id()));
        let go = |sha512: String, size: u64| {
            let r = Release { version: "9.0.0".into(), file: "x".into(), sha512, size, notes: String::new() };
            let (at, part, done) = (at.clone(), part.clone(), std::sync::Arc::new(AtomicU64::new(0)));
            let d = done.clone();
            (super::super::api::runtime().block_on(async move { take(&at, &r, &part, &d).await }), done.load(Relaxed))
        };
        assert_eq!(go(sum(b"hello"), 5), (Ok(()), 5));
        assert_eq!(std::fs::read(&part).unwrap(), b"hello");
        assert!(go(sum(b"hellO"), 5).0.is_err());
        assert!(go(sum(b"hello"), 6).0.is_err());
        assert!(go(sum(b"hello"), 4).0.is_err());
        let _ = std::fs::remove_file(part);
    }
}
