//! Linux 的剪贴板没有地方存东西，要由放进去的程序一直拿着，所以留着不丢
use crate::core::media::Pic;
use crate::core::tongue::tr;
use arboard::{Clipboard, ImageData};
use std::sync::Mutex;

static HELD: Mutex<Option<Clipboard>> = Mutex::new(None);

/// 会等一小会儿，不要在界面线程上用
pub fn picture(p: &Pic) -> Result<(), String> {
    let no = |_| tr("没能放进剪贴板").to_string();
    let mut held = HELD.lock().unwrap();
    if held.is_none() { *held = Some(Clipboard::new().map_err(no)?) }
    let clip = held.as_mut().unwrap();
    // 动图放成文件才会动，只留最近这一个
    if p.kind == "gif" {
        let dir = std::env::temp_dir().join("music-party-copy");
        let name: String = p.name.chars().map(|c| if c == '/' || c == '\0' { '_' } else { c }).collect();
        let path = dir.join(format!("{}.gif", name.trim_matches(['.', ' '])));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, &p.data)).map_err(|_| tr("没能准备好要复制的图片"))?;
        return clip.set().file_list(&[path]).map_err(no);
    }
    let img = image::load_from_memory(&p.data).map_err(|_| tr("这张图片打不开"))?.to_rgba8();
    let (width, height) = (img.width() as usize, img.height() as usize);
    clip.set_image(ImageData { width, height, bytes: img.into_raw().into() }).map_err(no)
}
