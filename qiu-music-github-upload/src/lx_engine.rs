//! 洛雪音乐自定义源脚本引擎。
//! 用 QuickJS 在沙箱里执行洛雪标准 .js 音源脚本，注入 globalThis.lx，
//! 捕获 inited 事件声明的源与 request 事件处理器，实现 musicUrl 取链。
//!
//! 设计取舍：每次取链创建一个独立 Runtime/Context（脚本很轻，代价可忽略），
//! 彻底规避 QuickJS 非线程安全 + handler 生命周期的问题，也天然支持任意并发请求。

use rquickjs::{Context, Ctx, Function, Object, Persistent, Promise, Runtime, Value};
use std::cell::RefCell;

thread_local! {
    static REQ_HANDLER: RefCell<Option<Persistent<Function<'static>>>> = const { RefCell::new(None) };
    static SOURCES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static HTTP: RefCell<Option<reqwest::blocking::Client>> = const { RefCell::new(None) };
}

fn on_fn<'js>(ctx: Ctx<'js>, name: String, handler: Function<'js>) -> rquickjs::Result<()> {
    if name == "request" {
        let p = Persistent::save(&ctx, handler);
        REQ_HANDLER.with(|h| *h.borrow_mut() = Some(p));
    }
    Ok(())
}

fn send_fn<'js>(_ctx: Ctx<'js>, name: String, data: Value<'js>) -> rquickjs::Result<()> {
    if name == "inited" {
        if let Some(obj) = data.as_object() {
            if let Ok(sources) = obj.get::<_, Object>("sources") {
                let keys: Vec<String> = sources.keys().flatten().collect();
                SOURCES.with(|s| *s.borrow_mut() = keys);
            }
        }
    }
    Ok(())
}

fn request_fn<'js>(
    ctx: Ctx<'js>,
    url: String,
    _options: Value<'js>,
    callback: Function<'js>,
) -> rquickjs::Result<()> {
    // 与搜索/封面共用节流节奏，避免脚本取链把接口打到限流
    if crate::music::gd_cooling(&url) {
        let resp = Object::new(ctx.clone())?;
        let msg = "GD Studio 接口限流冷却中".to_string();
        err_msg(msg.clone());
        let _: () = callback.call((msg, resp))?;
        return Ok(());
    }
    crate::music::throttle();
    let result = HTTP.with(|c| match c.borrow().as_ref() {
        Some(client) => {
            let is_netease = url.contains("music.163.com");
            let mut req = client
                .get(&url)
                .timeout(std::time::Duration::from_secs(15))
                .header(
                    "User-Agent",
                    if is_netease {
                        crate::music::UA_BROWSER
                    } else {
                        "Mozilla/5.0 (Melody/1.0)"
                    },
                );
            if is_netease {
                req = req.header("Referer", "https://music.163.com/");
            }
            match req.send() {
                Ok(resp) => {
                    let status = resp.status();
                    crate::music::note_gd_response(&url, status.as_u16());
                    match resp.text() {
                        Ok(text) if status.is_success() => Ok(text),
                        Ok(_) => Err(format!("HTTP {status}")),
                        Err(e) => Err(e.to_string()),
                    }
                }
                Err(e) => Err(e.to_string()),
            }
        }
        None => Err("http client not set".to_string()),
    });

    let resp = Object::new(ctx.clone())?;
    match result {
        Ok(body) => {
            resp.set("body", body)?;
            let _: () = callback.call((rquickjs::Null, resp))?;
        }
        Err(e) => {
            err_msg(e.to_string());
            let _: () = callback.call((e.to_string(), resp))?;
        }
    }
    Ok(())
}

thread_local! {
    static LAST_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn err_msg(s: String) {
    LAST_ERROR.with(|e| *e.borrow_mut() = Some(s));
}

pub struct MusicInfo {
    pub name: String,
    pub singer: String,
    pub source: String,
    pub songmid: String,
    pub quality: String,
}

/// 用洛雪脚本解析出歌曲的真实播放 URL。
/// script: 洛雪标准音源脚本源码
pub fn resolve_url(script: &str, info: &MusicInfo) -> Result<String, String> {
    // 重置线程局部状态，并清理上一次遗留的 Persistent 引用（防止退出断言）
    REQ_HANDLER.with(|h| *h.borrow_mut() = None);
    SOURCES.with(|s| *s.borrow_mut() = Vec::new());
    LAST_ERROR.with(|e| *e.borrow_mut() = None);

    // 复用全局客户端（连接池 + TLS 会话复用），避免每次取链都重新握手
    let client = crate::music::client().map_err(|e| e.clone())?.clone();
    HTTP.with(|c| *c.borrow_mut() = Some(client));

    let runtime = Runtime::new().map_err(|e| format!("{:?}", e))?;
    let context = Context::full(&runtime).map_err(|e| format!("{:?}", e))?;

    let outcome: rquickjs::Result<String> = context.with(|ctx| {
        let lx = Object::new(ctx.clone())?;

        let events = Object::new(ctx.clone())?;
        events.set("inited", "inited")?;
        events.set("request", "request")?;
        events.set("updateAlert", "updateAlert")?;
        lx.set("EVENT_NAMES", events)?;
        lx.set("version", "1.2.0")?;
        lx.set("env", "desktop")?;
        lx.set("on", Function::new(ctx.clone(), on_fn)?)?;
        lx.set("send", Function::new(ctx.clone(), send_fn)?)?;
        lx.set("request", Function::new(ctx.clone(), request_fn)?)?;
        ctx.globals().set("lx", lx)?;

        ctx.eval::<(), _>(script)?;

        let handler = REQ_HANDLER
            .with(|h| h.borrow().as_ref().map(|p| p.clone()))
            .ok_or(rquickjs::Error::Exception)?;
        let handler = handler.restore(&ctx)?;

        let music_info = Object::new(ctx.clone())?;
        music_info.set("name", info.name.as_str())?;
        music_info.set("singer", info.singer.as_str())?;
        music_info.set("source", info.source.as_str())?;
        music_info.set("songmid", info.songmid.as_str())?;
        music_info.set("id", info.songmid.as_str())?;

        let req_info = Object::new(ctx.clone())?;
        req_info.set("type", info.quality.as_str())?;
        req_info.set("musicInfo", music_info)?;

        let arg = Object::new(ctx.clone())?;
        arg.set("source", "wy")?;
        arg.set("action", "musicUrl")?;
        arg.set("info", req_info)?;

        let promise: Promise = handler.call((arg,))?;
        let url: String = promise.finish()?;
        Ok(url)
    });

    // 在 drop runtime 前清空持久引用，避免 QuickJS GC 断言
    REQ_HANDLER.with(|h| *h.borrow_mut() = None);
    HTTP.with(|c| *c.borrow_mut() = None);

    match outcome {
        Ok(url) => Ok(url),
        Err(e) => {
            let detail = LAST_ERROR.with(|x| x.borrow().clone());
            Err(detail.unwrap_or_else(|| format!("{:?}", e)))
        }
    }
}

/// 初始化时探测脚本声明了哪些源（轻量执行，不取链）
pub fn declared_sources(script: &str) -> Vec<String> {
    REQ_HANDLER.with(|h| *h.borrow_mut() = None);
    SOURCES.with(|s| *s.borrow_mut() = Vec::new());
    HTTP.with(|c| *c.borrow_mut() = None);

    HTTP.with(|c| *c.borrow_mut() = None);

    let runtime = match Runtime::new() {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    let context = match Context::full(&runtime) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };

    let _: rquickjs::Result<()> = context.with(|ctx| {
        let lx = Object::new(ctx.clone())?;
        let events = Object::new(ctx.clone())?;
        events.set("inited", "inited")?;
        events.set("request", "request")?;
        events.set("updateAlert", "updateAlert")?;
        lx.set("EVENT_NAMES", events)?;
        lx.set("version", "1.2.0")?;
        lx.set("env", "desktop")?;
        lx.set("on", Function::new(ctx.clone(), on_fn)?)?;
        lx.set("send", Function::new(ctx.clone(), send_fn)?)?;
        lx.set("request", Function::new(ctx.clone(), request_fn)?)?;
        ctx.globals().set("lx", lx)?;
        ctx.eval::<(), _>(script)?;
        Ok(())
    });

    let src = SOURCES.with(|s| s.borrow().clone());
    REQ_HANDLER.with(|h| *h.borrow_mut() = None);
    HTTP.with(|c| *c.borrow_mut() = None);
    src
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_sources_reads_inited_event() {
        let script = r#"
            const { EVENT_NAMES, on, send } = globalThis.lx
            on(EVENT_NAMES.request, () => Promise.resolve(''))
            send(EVENT_NAMES.inited, { sources: {
                wy: { name: '网易云', actions: ['musicUrl'] },
                kw: { name: '酷我', actions: ['musicUrl'] }
            }})
        "#;
        let mut sources = declared_sources(script);
        sources.sort();
        assert_eq!(sources, vec!["kw".to_string(), "wy".to_string()]);
    }
}
