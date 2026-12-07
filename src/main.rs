//! pm-report-gpui 主入口：打开主窗口渲染 Excel 比对主视图。
//!
//! 窗口创建与 `with_assets` 用法：`gpui_kit::application()` 内嵌图标资源，
//! 保证组件库的 loading spinner 等图标可正常渲染。

mod model;
mod service;
mod utils;
mod views;

use gpui_kit::assets::Assets;
use gpui_kit::{AppContext as _, SharedString, WindowBounds, WindowOptions, size};

use views::excel_diff_db::ExcelDiffDb;

/// 程序入口：初始化组件库与图标资源，打开主窗口。
fn main() {
    gpui_kit::application()
        .with_assets(Assets) // 内嵌 Lucide 图标（组件 loading spinner 等依赖）
        .run(|cx| {
            gpui_kit::init(cx);
            // 将 UI 全部汉化（日历星期/月份、Input 右键菜单等组件文案），
            // 符合本项目中文化定位，避免跟随系统语言导致混合语言 UI
            gpui_kit::component::set_locale("zh-CN");
            // 主窗口尺寸（用户指定）：可视区域（排除任务栏）宽高各 80%
            let visible = cx
                .primary_display()
                .map(|d| d.visible_bounds())
                .unwrap_or_default();
            let win_size = size(visible.size.width * 0.8, visible.size.height * 0.8);
            gpui_kit::open_window(
                WindowOptions {
                    // 相对可视区域居中（对照 Java setX/setY 手动居中）
                    window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds::centered(
                        None, win_size, cx,
                    ))),
                    titlebar: Some(gpui_kit::TitlebarOptions {
                        title: Some(SharedString::from("项目管理报表工具")),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    // 主视图直接作为窗口根：构建后挂接搜索订阅
                    cx.new(|cx| {
                        let mut view = ExcelDiffDb::new(window, cx);
                        view.watch_search(cx);
                        view
                    })
                },
            )
            .expect("打开主窗口失败");
        });
}
