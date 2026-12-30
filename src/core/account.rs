//! 本机保存的登录。凭据只在这里读写，不打印、不进日志。
use crate::core::tongue::tr;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::process::Command;
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub uid: String,
    pub nickname: String,
    #[serde(default, rename = "savedAt")]
    pub saved_at: String,
    cookies: BTreeMap<String, String>,
}

// 手写 Debug：避免凭据随调试输出泄露
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account").field("nickname", &self.nickname).finish_non_exhaustive()
    }
}

impl Account {
    pub fn new(uid: String, nickname: String, cookies: BTreeMap<String, String>) -> Self {
        Self { uid, nickname, saved_at: String::new(), cookies }
    }
    pub fn uid_num(&self) -> u64 {
        self.uid.parse().unwrap_or(0)
    }
    pub(crate) fn cookie_header(&self) -> String {
        self.cookies.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ")
    }
}

pub fn data_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| Some(std::env::home_dir()?.join(".local/share")));
    base.unwrap_or_else(std::env::temp_dir).join("music-party")
}

fn store() -> PathBuf {
    data_dir().join("accounts")
}

/// 槽位名只取 a–z，避免拼出目录之外的路径
fn file(slot: &str) -> Result<PathBuf> {
    if slot.is_empty() || !slot.bytes().all(|b| b.is_ascii_lowercase()) {
        bail!("{}", tr("账号槽位名无效"));
    }
    Ok(store().join(format!("{slot}.json")))
}

pub fn load(slot: &str) -> Result<Account> {
    let text = fs::read_to_string(file(slot)?).context(tr("没有保存的登录"))?;
    serde_json::from_str(&text).context(tr("登录文件损坏"))
}

/// 所有已保存的账号，按槽位排序
pub fn list() -> Vec<(String, Account)> {
    let Ok(dir) = fs::read_dir(store()) else { return vec![] };
    let mut out: Vec<_> = dir
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(str::to_owned))
        .filter_map(|slot| load(&slot).ok().map(|a| (slot, a)))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// 删掉一个账号保存的登录。按 uid 找，不会误删别的账号
pub fn remove(uid: &str) -> Result<()> {
    for (slot, _) in list().into_iter().filter(|(_, a)| a.uid == uid) {
        fs::remove_file(file(&slot)?)?
    }
    Ok(())
}

/// 保存：同一账号沿用原槽位；目录只允许当前系统用户访问。
pub fn save(acc: &Account) -> Result<String> {
    let known = list();
    let slot = known.iter().find(|(_, a)| a.uid == acc.uid).map(|(s, _)| s.clone()).or_else(|| {
        ('a'..='z').map(String::from).find(|s| !known.iter().any(|(k, _)| k == s) && !store().join(format!("{s}.json")).exists())
    });
    let slot = slot.context(tr("账号已满"))?;
    let dir = store();
    fs::create_dir_all(&dir)?;
    #[cfg(windows)]
    {
        let who = format!("{}\\{}", std::env::var("USERDOMAIN")?, std::env::var("USERNAME")?);
        let ok = Command::new("icacls").arg(&dir).args(["/inheritance:r", "/grant:r", &format!("{who}:(OI)(CI)F")]).output()?.status.success();
        if !ok {
            bail!("{}", tr("无法限制登录目录的访问权限，未保存"));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).context(tr("无法限制登录目录的访问权限，未保存"))?;
    }
    let path = file(&slot)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(acc)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(&tmp, &path)?;
    Ok(slot)
}
