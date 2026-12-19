//! Melody CLI 入口（桌面版见 `desktop/`）。
//!
//! 启动方式：直接运行可执行文件；可通过环境变量配置监听地址：
//!   MELODY_PORT=9000 MELODY_HOST=127.0.0.1 melody
//! 前端资源、洛雪音源脚本均已嵌入二进制，单文件即可运行。

use melody::server::{self, AppState};

fn print_help() {
    println!(
        "Melody v{} - 像刷视频一样听歌\n\
         用法: melody [选项]\n\n\
         选项:\n\
           -h, --help     显示帮助\n\
           -V, --version  显示版本\n\n\
         环境变量:\n\
           MELODY_PORT     监听端口（默认 7788）\n\
           MELODY_HOST     监听地址（默认 127.0.0.1）\n\
           MELODY_DATA_DIR 收藏数据目录（默认用户数据目录）\n\n\
         启动后打开 http://127.0.0.1:7788",
        env!("CARGO_PKG_VERSION")
    );
}

#[tokio::main]
async fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("-h") | Some("--help") => {
            print_help();
            return;
        }
        Some("-V") | Some("--version") => {
            println!("melody {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some(other) => {
            eprintln!("未知参数: {}\n试试 --help 查看用法。", other);
            std::process::exit(2);
        }
        None => {}
    }

    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_target(false)
        .init();

    let port: u16 = std::env::var("MELODY_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(7788);
    let host = std::env::var("MELODY_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let addr = format!("{}:{}", host, port);

    let state = AppState::new();

    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!(
                "启动失败：无法监听 {}（{}）。\n可能是端口被占用，试试 MELODY_PORT=9000 melody",
                addr, e
            );
            std::process::exit(1);
        }
    };
    tracing::info!(
        "Melody v{} 已启动 → http://{}",
        env!("CARGO_PKG_VERSION"),
        addr
    );
    if let Err(e) = axum::serve(listener, server::router(state)).await {
        eprintln!("服务异常退出: {e}");
        std::process::exit(1);
    }
}
