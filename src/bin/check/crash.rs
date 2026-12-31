//! 出一次错，看有没有记下来。只写到 MP_STATE 指的临时目录；`how` 为 thread、main 或 memory
use music_party::core::crash;

pub fn run(how: &str) {
    if std::env::var_os("MP_STATE").is_none() {
        return println!("STOP 先把 MP_STATE 设成临时目录");
    }
    println!("上次意外退出 {}，已有 {} 份", crash::fresh(), crash::all().len());
    crash::watch();
    match how {
        "thread" => println!("线程出错后程序还在 {}", std::thread::Builder::new().name("side".into()).spawn(|| panic!("试一下")).unwrap().join().is_err()),
        "main" => panic!("试一下"),
        "memory" => unsafe { std::ptr::null_mut::<u8>().wrapping_add(8).write_volatile(1) },
        _ => {}
    }
    for p in crash::all() {
        println!("---- {}\n{}", p.file_name().unwrap().display(), std::fs::read_to_string(&p).unwrap_or_default())
    }
}
