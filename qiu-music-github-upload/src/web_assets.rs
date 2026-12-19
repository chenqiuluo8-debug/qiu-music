//! 前端资源（编译期嵌入二进制，运行时零外部依赖）。
//! 这保证单个 exe 可以从任意目录运行，包括带空格的路径。

use axum::{
    body::Body,
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
};

pub const INDEX_HTML: &str = include_str!("../web/index.html");
pub const STYLE_CSS: &str = include_str!("../web/style.css");
pub const APP_JS: &str = include_str!("../web/app.js");
pub const LYRICS_HTML: &str = include_str!("../web/lyrics.html");

pub async fn index() -> Response {
    let mut r = Html(INDEX_HTML).into_response();
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        "no-cache".parse().expect("valid cache control"),
    );
    r
}

pub async fn style() -> Response {
    static_response(STYLE_CSS, "text/css; charset=utf-8")
}

pub async fn app_js() -> Response {
    static_response(APP_JS, "application/javascript; charset=utf-8")
}

/// 桌面歌词悬浮窗页面（由桌面端以 App 资源方式加载，自带样式与脚本）
pub async fn lyrics() -> Response {
    let mut r = Response::new(Body::from(LYRICS_HTML));
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        "text/html; charset=utf-8"
            .parse()
            .expect("valid content type"),
    );
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        "no-cache".parse().expect("valid cache control"),
    );
    r
}

pub async fn favicon() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

fn static_response(body: &'static str, content_type: &'static str) -> Response {
    let mut r = Response::new(Body::from(body));
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        content_type.parse().expect("valid content type"),
    );
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        "no-cache".parse().expect("valid cache control"),
    );
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_assets_are_nonempty() {
        assert!(
            INDEX_HTML.contains("<html") || INDEX_HTML.contains("<!DOCTYPE"),
            "index.html 未嵌入"
        );
        assert!(STYLE_CSS.len() > 100, "style.css 未嵌入");
        assert!(APP_JS.contains("fetch"), "app.js 未嵌入");
        assert!(
            LYRICS_HTML.contains("get_lyrics_state"),
            "lyrics.html 未嵌入"
        );
    }

    #[tokio::test]
    async fn asset_routes_set_content_type() {
        assert_eq!(
            style().await.headers()[header::CONTENT_TYPE],
            "text/css; charset=utf-8"
        );
        assert_eq!(
            app_js().await.headers()[header::CONTENT_TYPE],
            "application/javascript; charset=utf-8"
        );
    }
}
