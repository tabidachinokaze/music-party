//! 官方网页出声小样。命令从 `probe-out/web.cmd` 读取（每行 `名称 参数`），结果写到 `probe-out/web.log`。
use std::{fs, io::Write, path::PathBuf, time::Duration};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::{WebContext, WebViewBuilder};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../probe-out"));
    let (cmd, log) = (out.join("web.cmd"), out.join("web.log"));
    let _ = fs::remove_file(&cmd);
    fs::write(&log, "")?;
    let data = PathBuf::from(std::env::var("LOCALAPPDATA")?).join("music-party").join("web");

    let events = EventLoopBuilder::<String>::with_user_event().build();
    let window = WindowBuilder::new().with_title("一起听：官方网页小样").with_inner_size(LogicalSize::new(1100., 760.)).build(&events)?;
    let mut ctx = WebContext::new(Some(data));
    let view = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url("https://music.163.com/")
        .with_initialization_script(include_str!("page.js"))
        .with_ipc_handler(move |r| {
            if let Ok(mut f) = fs::OpenOptions::new().append(true).open(&log) {
                let _ = writeln!(f, "{}", r.body());
            }
        })
        .build(&window)?;

    let send = events.create_proxy();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(100));
            let Ok(text) = fs::read_to_string(&cmd) else { continue };
            let _ = fs::remove_file(&cmd);
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                if let Some(ms) = line.strip_prefix("wait ") {
                    std::thread::sleep(Duration::from_millis(ms.trim().parse().unwrap_or(0)));
                } else if send.send_event(line.trim().to_owned()).is_err() {
                    return;
                }
            }
        }
    });

    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            Event::UserEvent(line) if line == "quit" => *flow = ControlFlow::Exit,
            Event::UserEvent(line) if line == "hide" || line == "show" => window.set_visible(line == "show"),
            Event::UserEvent(line) => {
                let (name, arg) = line.split_once(' ').unwrap_or((&line, ""));
                // 只接受字母命令和数字参数
                if name.chars().all(|c| c.is_ascii_alphabetic()) && (arg.is_empty() || arg.parse::<f64>().is_ok()) {
                    let arg = if arg.is_empty() { String::new() } else { format!(",{arg}") };
                    let _ = view.evaluate_script(&format!("window.__mp&&__mp.run('{name}'{arg})"));
                }
            }
            _ => {}
        }
    });
}
