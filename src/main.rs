use serde::{Deserialize, Serialize};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Window, WindowBuilder},
};
use wry::{Rect, WebView, WebViewBuilder};

const CHROME_H: f64 = 96.0;
const HOME: &str = "https://www.google.com";
const KEYWORDS: &[&str] = &["佐久間まゆ", "sakuma mayu", "mayu sakuma"];
const CHROME_HTML: &str = include_str!("chrome.html");

enum UserEvent {
    Chrome(String),
    Loaded(u64, String),
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum Cmd {
    Back,
    Forward,
    Reload,
    Go { url: String },
    NewTab,
    Select { id: u64 },
    Close { id: u64 },
}

#[derive(Serialize)]
struct TabInfo {
    id: u64,
    url: String,
}

#[derive(Serialize)]
struct State {
    tabs: Vec<TabInfo>,
    active: u64,
}

struct Tab {
    id: u64,
    url: String,
    view: WebView,
}

struct Browser {
    chrome: WebView,
    tabs: Vec<Tab>,
    active: u64,
    next_id: u64,
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(w, h).into(),
    }
}

#[cfg(not(target_os = "linux"))]
fn build_view(window: &Window, b: WebViewBuilder, r: Rect) -> wry::Result<WebView> {
    b.with_bounds(r).build_as_child(window)
}

#[cfg(target_os = "linux")]
fn build_view(window: &Window, b: WebViewBuilder, _r: Rect) -> wry::Result<WebView> {
    use tao::platform::unix::WindowExtUnix;
    use wry::WebViewBuilderExtUnix;
    let vbox = window.default_vbox().expect("GTK のウインドウが必要です");
    b.build_gtk(vbox)
}

fn block_script() -> String {
    let kw = serde_json::to_string(
        &KEYWORDS.iter().map(|k| k.to_lowercase()).collect::<Vec<_>>(),
    )
    .unwrap_or_else(|_| "[]".into());
    format!(
        r#"(function(){{
  const KW = {kw};
  function check() {{
    const t = (location.href + " " + document.title).toLowerCase();
    if (KW.some(k => t.includes(k))) {{
      document.documentElement.innerHTML =
        '<body style="margin:0;background:#F8FAFD;color:#1B1C1E;font:16px sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;">このページは保護されています</body>';
    }}
  }}
  check();
  new MutationObserver(check).observe(document, {{ subtree: true, childList: true }});
}})();"#
    )
}

fn normalize(input: &str) -> String {
    let t = input.trim();
    if t.starts_with("http://") || t.starts_with("https://") {
        t.to_string()
    } else if !t.contains(' ') && t.contains('.') {
        format!("https://{t}")
    } else {
        format!("https://www.google.com/search?q={}", t.replace(' ', "+"))
    }
}

impl Browser {
    fn open(
        &mut self,
        window: &Window,
        proxy: &EventLoopProxy<UserEvent>,
        url: &str,
    ) -> wry::Result<()> {
        let id = self.next_id;
        self.next_id += 1;
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        let p = proxy.clone();
        let builder = WebViewBuilder::new()
            .with_url(url)
            .with_initialization_script(&block_script())
            .with_on_page_load_handler(move |_, u| {
                let _ = p.send_event(UserEvent::Loaded(id, u));
            });
        let view = build_view(
            window,
            builder,
            rect(0.0, CHROME_H, size.width, (size.height - CHROME_H).max(0.0)),
        )?;
        for t in &self.tabs {
            t.view.set_visible(false)?;
        }
        self.tabs.push(Tab {
            id,
            url: url.to_string(),
            view,
        });
        self.active = id;
        Ok(())
    }

    fn show(&mut self, id: u64) -> wry::Result<()> {
        for t in &self.tabs {
            t.view.set_visible(t.id == id)?;
        }
        self.active = id;
        Ok(())
    }

    fn close(&mut self, id: u64) {
        if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
            self.tabs.remove(i);
        }
    }

    fn current(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == self.active)
    }

    fn sync(&self) {
        let st = State {
            tabs: self
                .tabs
                .iter()
                .map(|t| TabInfo {
                    id: t.id,
                    url: t.url.clone(),
                })
                .collect(),
            active: self.active,
        };
        let json = serde_json::to_string(&st).unwrap_or_else(|_| "{}".into());
        let _ = self.chrome.evaluate_script(&format!("render({json})"));
    }

    fn resize(&self, w: f64, h: f64) {
        let _ = self.chrome.set_bounds(rect(0.0, 0.0, w, CHROME_H));
        for t in &self.tabs {
            let _ = t
                .view
                .set_bounds(rect(0.0, CHROME_H, w, (h - CHROME_H).max(0.0)));
        }
    }
}

fn main() -> wry::Result<()> {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("ALBA Browser")
        .with_inner_size(LogicalSize::new(1200.0, 800.0))
        .build(&event_loop)
        .expect("ウインドウを作れませんでした");

    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let p = proxy.clone();
    let chrome_builder = WebViewBuilder::new()
        .with_html(CHROME_HTML)
        .with_ipc_handler(move |req| {
            let _ = p.send_event(UserEvent::Chrome(req.body().to_string()));
        });
    let chrome = build_view(&window, chrome_builder, rect(0.0, 0.0, size.width, CHROME_H))?;

    let mut browser = Browser {
        chrome,
        tabs: Vec::new(),
        active: 0,
        next_id: 1,
    };
    browser.open(&window, &proxy, HOME)?;
    browser.sync();

    event_loop.run(move |event, _, control| {
        *control = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control = ControlFlow::Exit,

            Event::WindowEvent {
                event: WindowEvent::Resized(s),
                ..
            } => {
                let l = s.to_logical::<f64>(window.scale_factor());
                browser.resize(l.width, l.height);
            }

            Event::UserEvent(UserEvent::Loaded(id, url)) => {
                if let Some(t) = browser.tabs.iter_mut().find(|t| t.id == id) {
                    t.url = url;
                }
                browser.sync();
            }

            Event::UserEvent(UserEvent::Chrome(msg)) => {
                let Ok(cmd) = serde_json::from_str::<Cmd>(&msg) else {
                    return;
                };
                match cmd {
                    Cmd::Back => {
                        if let Some(t) = browser.current() {
                            let _ = t.view.evaluate_script("history.back()");
                        }
                    }
                    Cmd::Forward => {
                        if let Some(t) = browser.current() {
                            let _ = t.view.evaluate_script("history.forward()");
                        }
                    }
                    Cmd::Reload => {
                        if let Some(t) = browser.current() {
                            let _ = t.view.evaluate_script("location.reload()");
                        }
                    }
                    Cmd::Go { url } => {
                        let url = normalize(&url);
                        if let Some(t) = browser.current() {
                            let _ = t.view.load_url(&url);
                        }
                    }
                    Cmd::NewTab => {
                        let _ = browser.open(&window, &proxy, HOME);
                    }
                    Cmd::Select { id } => {
                        let _ = browser.show(id);
                    }
                    Cmd::Close { id } => {
                        browser.close(id);
                        if browser.tabs.is_empty() {
                            let _ = browser.open(&window, &proxy, HOME);
                        } else if browser.current().is_none() {
                            let last = browser.tabs.last().map(|t| t.id).unwrap_or(0);
                            let _ = browser.show(last);
                        }
                    }
                }
                browser.sync();
            }

            _ => {}
        }
    });
}
