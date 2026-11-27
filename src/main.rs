//! tools-gpui 主入口：空窗口骨架。
//!
//! 窗口创建与 `with_assets` 用法沿用 Task 1 Spike 验证结论（见
//! `docs/superpowers/plans/spike-notes.md`）；spike 验证代码已移除，
//! 后续任务在 `views` 下挂载各功能视图。

mod model;
mod service;
mod utils;

use gpui_kit::assets::Assets;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AppContext as _, Context, IntoElement, Render, SharedString, Styled as _, Window, WindowOptions,
    div,
};

/// 空主视图：占位容器，后续任务替换为多视图导航
struct MainView;

impl Render for MainView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
    }
}

/// 程序入口：初始化组件库与图标资源，打开主窗口
fn main() {
    gpui_kit::application()
        .with_assets(Assets) // 内嵌 Lucide 图标（组件 loading spinner 等依赖）
        .run(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(
                WindowOptions {
                    titlebar: Some(gpui_kit::TitlebarOptions {
                        title: Some(SharedString::from("工具集")),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                |_, cx| cx.new(|_| MainView),
            )
            .expect("打开主窗口失败");
        });
}
