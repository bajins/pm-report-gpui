//! tools-gpui 主入口：打开主窗口渲染 Excel 比对主视图。
//!
//! 窗口创建与 `with_assets` 用法沿用 Task 1 Spike 验证结论（见
//! `docs/superpowers/plans/spike-notes.md`）。

mod model;
mod service;
mod utils;
mod views;

use gpui_kit::assets::Assets;
use gpui_kit::{
    AppContext as _, SharedString, WindowOptions,
};

use views::excel_diff_db::ExcelDiffDb;

/// 程序入口：初始化组件库与图标资源，打开主窗口。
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
