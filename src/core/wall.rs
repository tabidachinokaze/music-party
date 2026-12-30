//! 自定义背景：选中的图片缩小后另存一份，原图挪走也不影响。
use crate::core::tongue::tr;
use super::memo;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage, RgbaImage, imageops::FilterType};
use std::{io::Cursor, path::{Path, PathBuf}};

/// 与 Electron 版一致：文件不超过 20 MB
const MAX_BYTES: u64 = 20 << 20;
const MAX_SIDE: u32 = 16_384;

fn file() -> PathBuf {
    memo::dir().join("wall.jpg")
}

/// 读图并按拍摄方向摆正，最长边缩到 2560
pub fn read(path: &Path) -> Result<RgbImage, String> {
    let size = std::fs::metadata(path).map_err(|_| tr("打不开这个文件"))?.len();
    if size == 0 || size > MAX_BYTES {
        return Err(tr("图片要在 20 MB 以内").into());
    }
    decode(&std::fs::read(path).map_err(|_| tr("打不开这个文件"))?)
}
fn decode(bytes: &[u8]) -> Result<RgbImage, String> {
    const BAD: &str = "请选 PNG、JPEG 或 WebP 图片";
    let mut r = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| tr(BAD))?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(MAX_SIDE), Some(MAX_SIDE));
    r.limits(limits);
    let mut d = r.into_decoder().map_err(|_| tr(BAD))?;
    let turn = d.orientation().ok();
    let mut img = DynamicImage::from_decoder(d).map_err(|_| tr("这张图片读不出来，换一张试试"))?;
    if let Some(t) = turn {
        img.apply_orientation(t)
    }
    if img.width().max(img.height()) > 2560 {
        img = img.resize(2560, 2560, FilterType::Triangle)
    }
    // 透明处垫白
    let rgba = img.to_rgba8();
    Ok(RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let on = |v: u8| ((v as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8;
        image::Rgb([on(r), on(g), on(b)])
    }))
}
pub fn keep(img: &RgbImage) -> Result<(), String> {
    keep_at(img, &file())
}
fn keep_at(img: &RgbImage, to: &Path) -> Result<(), String> {
    let mut out = Cursor::new(vec![]);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(img).map_err(|_| tr("没能保存背景"))?;
    let tmp = to.with_extension("tmp");
    to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&tmp, out.into_inner())).and_then(|_| std::fs::rename(&tmp, to)).map_err(|_| tr("没能保存背景").into())
}
pub fn kept() -> Option<RgbImage> {
    decode(&std::fs::read(file()).ok()?).ok()
}
pub fn forget() {
    let _ = std::fs::remove_file(file());
}

/// 模糊 0 不模糊、1 轻、2 重；输出界面库要的 BGRA。模糊时先缩小，又快又不损失观感
pub fn soften(img: &RgbImage, blur: u8) -> RgbaImage {
    let img = DynamicImage::ImageRgb8(img.clone());
    let img = match blur {
        0 => img,
        1 => img.resize(960, 960, FilterType::Triangle).fast_blur(6.),
        _ => img.resize(480, 480, FilterType::Triangle).fast_blur(14.),
    };
    let mut out = img.into_rgba8();
    out.pixels_mut().for_each(|p| p.0.swap(0, 2));
    out
}

#[cfg(test)]
mod tests {
    use super::{decode, keep_at, read, soften};
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    #[test]
    fn reads_shrinks_and_swaps() {
        let mut b = Cursor::new(vec![]);
        RgbaImage::from_fn(3000, 10, |x, _| if x < 1500 { Rgba([200, 30, 10, 255]) } else { Rgba([0, 0, 0, 0]) }).write_to(&mut b, ImageFormat::Png).unwrap();
        let img = decode(&b.into_inner()).unwrap();
        assert_eq!((img.width(), img.get_pixel(5, 5).0, img.get_pixel(2500, 5).0), (2560, [200, 30, 10], [255, 255, 255]));
        assert_eq!(soften(&img, 0).get_pixel(5, 5).0, [10, 30, 200, 255]);
        assert_eq!(soften(&img, 2).width(), 480);
        assert!(decode(b"not a picture").is_err());
        // 存一份再读回；再存一次能盖掉旧的
        let at = std::env::temp_dir().join(format!("mp-wall-{}", std::process::id())).join("wall.jpg");
        for _ in 0..2 {
            keep_at(&img, &at).unwrap();
            assert_eq!(read(&at).unwrap().dimensions(), img.dimensions());
        }
        std::fs::remove_dir_all(at.parent().unwrap()).unwrap();
    }
}
