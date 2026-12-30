//! 把图片放进剪贴板。界面库只写 PNG、GIF 数据，很多程序认的是位图，动图认的是文件，所以自己写。
use crate::core::tongue::tr;
use crate::core::media::Pic;
use std::{ffi::c_void, io::Cursor, path::Path, time::Duration};

type Mem = *mut c_void;
#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(hwnd: *mut c_void) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, mem: Mem) -> Mem;
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, size: usize) -> Mem;
    fn GlobalLock(mem: Mem) -> *mut u8;
    fn GlobalUnlock(mem: Mem) -> i32;
    fn GlobalFree(mem: Mem) -> Mem;
}
const DIB: u32 = 8;
const FILES: u32 = 15;

fn named(name: &str) -> u32 {
    let w: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe { RegisterClipboardFormatW(w.as_ptr()) }
}
/// 剪贴板已经打开。交出去的内存归系统
fn put(format: u32, data: &[u8]) -> bool {
    unsafe {
        let mem = GlobalAlloc(2, data.len());
        if mem.is_null() {
            return false;
        }
        let to = GlobalLock(mem);
        if !to.is_null() {
            std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
            GlobalUnlock(mem);
            if format != 0 && !SetClipboardData(format, mem).is_null() {
                return true;
            }
        }
        GlobalFree(mem);
        false
    }
}
/// 24 位位图，从下往上排；透明的地方垫白，免得贴出来是黑的
fn dib(img: &image::RgbaImage) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let line = (w as usize * 3).next_multiple_of(4);
    let size = line * h as usize;
    let mut out = Vec::with_capacity(40 + size);
    for n in [40, w, h] { out.extend(n.to_le_bytes()) }
    for n in [1u16, 24] { out.extend(n.to_le_bytes()) }
    for n in [0, size as u32, 0, 0, 0, 0] { out.extend(n.to_le_bytes()) }
    for y in (0..h).rev() {
        let from = out.len();
        for x in 0..w {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            let on = |v: u8| ((v as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8;
            out.extend([on(b), on(g), on(r)])
        }
        out.resize(from + line, 0)
    }
    out
}
/// 一个文件的列表
fn files(path: &Path) -> Vec<u8> {
    let mut out = vec![];
    for n in [20u32, 0, 0, 0, 1] { out.extend(n.to_le_bytes()) }
    let name: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0, 0]).collect();
    out.extend(name.iter().flat_map(|c| c.to_le_bytes()));
    out
}
/// 每种写法一份，先放的优先。动图放成文件才会动，`dir` 是放它的地方，只留最近这一个
fn forms(p: &Pic, dir: &Path) -> Result<Vec<(u32, Vec<u8>)>, String> {
    let bad = || tr("这张图片打不开").to_string();
    let img = image::load_from_memory(&p.data).map_err(|_| bad())?.to_rgba8();
    let mut out = vec![];
    if p.kind == "gif" {
        let name: String = p.name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
        let path = dir.join(format!("{}.gif", name.trim_matches(['.', ' '])));
        std::fs::remove_dir_all(dir).ok();
        std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&path, &p.data)).map_err(|_| tr("没能准备好要复制的图片"))?;
        out.push((FILES, files(&path)));
        out.push((named("GIF"), p.data.clone()))
    }
    let png = if p.kind == "png" { p.data.clone() } else {
        let mut b = Cursor::new(vec![]);
        img.write_to(&mut b, image::ImageFormat::Png).map_err(|_| bad())?;
        b.into_inner()
    };
    out.push((named("PNG"), png));
    out.push((DIB, dib(&img)));
    Ok(out)
}
/// 会等一小会儿，不要在界面线程上用
pub fn picture(p: &Pic) -> Result<(), String> {
    let all = forms(p, &std::env::temp_dir().join("music-party-copy"))?;
    // 别的程序可能正占着
    for _ in 0..10 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            unsafe { EmptyClipboard() };
            let ok = all.iter().filter(|(f, d)| put(*f, d)).count() > 0;
            unsafe { CloseClipboard() };
            return if ok { Ok(()) } else { Err(tr("没能放进剪贴板").into()) };
        }
        std::thread::sleep(Duration::from_millis(30))
    }
    Err(tr("剪贴板正被别的程序占着，再试一次").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap_is_bottom_up_on_white() {
        let mut i = image::RgbaImage::new(1, 2);
        i.put_pixel(0, 0, image::Rgba([10, 20, 30, 255]));
        i.put_pixel(0, 1, image::Rgba([9, 9, 9, 0]));
        let d = dib(&i);
        assert_eq!((d.len(), d[0], d[4], d[8], d[14]), (48, 40, 1, 2, 24));
        assert_eq!(d[40..], [255, 255, 255, 0, 30, 20, 10, 0]);
    }
    #[test]
    fn gif_goes_first_as_a_file() {
        let mut data = Cursor::new(vec![]);
        image::RgbaImage::from_pixel(3, 3, image::Rgba([1, 2, 3, 255])).write_to(&mut data, image::ImageFormat::Gif).unwrap();
        let data = data.into_inner();
        let dir = std::env::temp_dir().join(format!("mp-clip-test-{}", std::process::id()));
        let all = forms(&Pic::new(data.clone(), "a/b?").unwrap(), &dir).unwrap();
        assert_eq!((all.len(), all[0].0, all[3].0), (4, FILES, DIB));
        let name = String::from_utf16(&all[0].1[20..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap();
        assert!(name.ends_with("a_b_.gif\0\0"));
        assert_eq!(std::fs::read(name.trim_end_matches('\0')).unwrap(), data);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(forms(&Pic { name: String::new(), data: vec![1], w: 1, h: 1, kind: "png" }, Path::new("x")).is_err());
    }
}
