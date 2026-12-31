//! 意外退出时在本机留一份记录：版本、系统、出错的位置。不上传，要不要发给别人由用户决定。
use super::{letter::ymd, memo};
use std::{
    fs,
    path::PathBuf,
    sync::Once,
    time::{SystemTime, UNIX_EPOCH},
};

/// 最多留几份
const KEEP: usize = 10;

fn dir() -> PathBuf {
    memo::dir().join("crash")
}
/// 上次退出是意外的，下次打开时说一声
fn mark() -> PathBuf {
    dir().join("new")
}

/// 从旧到新
pub fn all() -> Vec<PathBuf> {
    let mut l: Vec<_> = fs::read_dir(dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
    l.sort();
    l
}
/// 上次是不是意外退出的，只说一次
pub fn fresh() -> bool {
    fs::remove_file(mark()).is_ok()
}

/// `quit` 为程序跟着退出了
fn leave(what: &str, quit: bool) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let (s, (y, m, d)) = (now.as_secs(), ymd(now.as_secs() / 86400));
    let clock = (s / 3600 % 24, s / 60 % 60, s % 60);
    let text = format!(
        "Music Party {}\n{} {}\n{y}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC\n\n{what}\n",
        env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH, clock.0, clock.1, clock.2
    );
    let _ = fs::create_dir_all(dir());
    let _ = fs::write(dir().join(format!("{y}{m:02}{d:02}-{:02}{:02}{:02}-{:03}.txt", clock.0, clock.1, clock.2, now.subsec_millis())), text);
    if quit {
        let _ = fs::write(mark(), "");
    }
    let old = all();
    for p in &old[..old.len().saturating_sub(KEEP)] {
        let _ = fs::remove_file(p);
    }
}

/// 开始留意。后台线程出错时程序还在，也记下来
pub fn watch() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let main = std::thread::current().id();
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |i| {
            let t = std::thread::current();
            let word = i.payload_as_str().unwrap_or("?");
            let at = i.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_default();
            leave(&format!("panic in thread '{}'\n{at}\n{word}", t.name().unwrap_or("?")), t.id() == main);
            before(i)
        }));
        #[cfg(windows)]
        unsafe { win::SetUnhandledExceptionFilter(Some(win::fell)) };
    })
}

/// 不是 Rust 报的错：访问了不该访问的内存等，由系统通知
#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    #[repr(C)]
    pub struct Record {
        code: u32,
        flags: u32,
        next: *const Record,
        at: *const c_void,
    }
    #[repr(C)]
    pub struct Pointers {
        record: *const Record,
        context: *const c_void,
    }
    type Filter = unsafe extern "system" fn(*const Pointers) -> i32;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn SetUnhandledExceptionFilter(f: Option<Filter>) -> *const c_void;
        fn GetModuleHandleExW(flags: u32, at: *const c_void, out: *mut isize) -> i32;
        fn GetModuleFileNameW(module: isize, buf: *mut u16, size: u32) -> u32;
    }
    pub unsafe extern "system" fn fell(p: *const Pointers) -> i32 {
        /// 按地址找模块，不增加它的使用次数
        const BY_ADDRESS: u32 = 4 | 2;
        let (r, mut module, mut buf) = (unsafe { &*(*p).record }, 0isize, [0u16; 512]);
        let n = unsafe {
            GetModuleHandleExW(BY_ADDRESS, r.at, &mut module);
            if module == 0 { 0 } else { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) }
        };
        // 只留文件名，路径里有用户名
        let path = String::from_utf16_lossy(&buf[..n as usize]);
        let name = path.rsplit('\\').next().filter(|s| !s.is_empty()).unwrap_or("?");
        super::leave(&format!("exception 0x{:08X}\n{name}+0x{:X}", r.code, r.at as isize - module), true);
        // 接着按系统原来的做法退出
        0
    }
}
