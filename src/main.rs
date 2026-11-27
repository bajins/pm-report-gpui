//! gpui-kit 能力 Spike 验证程序（Task 1）
//!
//! 单窗口内逐项验证 6 点关键能力。窗口打开后启动一个自动验证序列，
//! 每项的执行结果写入窗口内日志区，全部执行完后把汇总写入窗口标题；
//! 无法程序化判定的项（表格表头视觉交互、rfd 真实弹窗、按钮 loading
//! 动画）保留手动触发按钮，标注「待人工验证」。
//!
//! 验证项与结论落点：`docs/superpowers/plans/spike-notes.md`

use gpui_kit::assets::Assets;
use gpui_kit::component::button::Button;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::label::Label;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Window, WindowHandle, WindowOptions, div, px,
};
use std::sync::mpsc;

// ---------------------------------------------------------------------------
// 表格 Delegate：验证 TableDelegate 自定义 render_th 内嵌按钮 + Popover
// ---------------------------------------------------------------------------

/// 表格数据委托：2 列 3 行示例数据；表头第 0 列渲染为可弹出说明的按钮
struct SpikeTableDelegate;

impl TableDelegate for SpikeTableDelegate {
    /// 列数：固定 2 列
    fn columns_count(&self, _: &App) -> usize {
        2
    }

    /// 行数：固定 3 行示例
    fn rows_count(&self, _: &App) -> usize {
        3
    }

    /// 按索引返回列定义（key, 显示名）
    fn column(&self, col_ix: usize, _: &App) -> Column {
        match col_ix {
            0 => Column::new("name", "名称"),
            _ => Column::new("value", "值"),
        }
    }

    /// 自定义表头单元格：第 0 列内嵌按钮，点击弹出 Popover 说明文字。
    /// 验证点：render_th 里可以直接放任意交互元素，gpui 元素是声明式返回。
    fn render_th(
        &mut self,
        col_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        if col_ix == 0 {
            // 按钮作为 Popover 的 trigger，content 闭包每次渲染时调用
            div().w_full().child(
                Popover::new("th-popover")
                    .trigger(Button::new("th-btn").label("名称 ⓘ").xsmall().ghost())
                    .arrow(true)
                    .content(|_, _, _| {
                        div().w_48().child(Label::new("自定义表头弹出的列说明"))
                    }),
            )
        } else {
            div().w_full().child(SharedString::from("值"))
        }
        .into_any_element()
    }

    /// 渲染数据单元格：简单文本
    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let text = match col_ix {
            0 => format!("行{row_ix}-名称"),
            _ => format!("行{row_ix}-值"),
        };
        div().child(text)
    }
}

// ---------------------------------------------------------------------------
// 主视图：自动验证日志 + 手动触发按钮 + 表格展示
// ---------------------------------------------------------------------------

/// Spike 主视图，持表格实体、日志与各验证项状态
struct SpikeView {
    /// 数据表格实体（delegate 模式：TableState 持有 TableDelegate）
    table: gpui_kit::Entity<TableState<SpikeTableDelegate>>,
    /// 逐项验证日志
    log: Vec<String>,
    /// 按钮 loading 态演示开关
    loading: bool,
    /// 主题当前是否暗色
    dark: bool,
    /// rfd 阻塞结果回传通道（后台线程 → 主线程轮询）
    rfd_rx: Option<mpsc::Receiver<Option<String>>>,
}

impl SpikeView {
    /// 追加一条日志并请求重绘
    fn log(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.log.push(msg.into());
        cx.notify();
    }
}

impl Render for SpikeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 轮询 rfd 后台线程结果（每帧渲染时检查一次，非阻塞 try_recv）
        if let Some(rx) = &self.rfd_rx {
            if let Ok(path) = rx.try_recv() {
                match path {
                    Some(p) => self.log(format!("[rfd] 用户选择了: {p}"), cx),
                    None => self.log("[rfd] 用户取消选择", cx),
                }
            }
        }

        let log_text = if self.log.is_empty() {
            SharedString::from("自动验证将在窗口打开后 12 秒内逐项执行…")
        } else {
            SharedString::from(self.log.join("\n"))
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            // 手动触发按钮区
            .child(
                div().flex().flex_wrap().gap_2()
                    // Toast（通知）——自动验证已跑过，可重复手动看效果
                    .child(Button::new("b-toast").label("Toast").small().on_click(
                        cx.listener(|this, _, window, cx| {
                            window.push_notification(
                                Notification::success("Toast 验证：这是一条成功通知"),
                                cx,
                            );
                            this.log("[手动] Toast 已推送", cx);
                        }),
                    ))
                    // 模态 Dialog
                    .child(Button::new("b-dialog").label("模态 Dialog").small().on_click(
                        cx.listener(|this, _, window, cx| {
                            window.open_dialog(cx, |dialog, _, _| {
                                dialog
                                    .title("模态对话框")
                                    .child(div().p_4().child(Label::new("Dialog 验证内容")))
                            });
                            this.log("[手动] Dialog 已打开", cx);
                        }),
                    ))
                    // rfd 文件对话框：std::thread 后台阻塞调用，结果经 channel 回传
                    .child(Button::new("b-rfd").label("rfd 文件框").small().on_click(
                        cx.listener(|this, _, _, cx| {
                            let (tx, rx) = mpsc::channel();
                            this.rfd_rx = Some(rx);
                            this.log("[手动] rfd 已在后台线程调起，选完后看日志", cx);
                            std::thread::spawn(move || {
                                let picked = rfd::FileDialog::new().pick_file();
                                let _ = tx.send(picked.map(|f| f.to_string_lossy().into_owned()));
                            });
                            cx.notify();
                        }),
                    ))
                    // 按钮 loading 态：点击进入 loading，2.5 秒后定时恢复
                    .child(
                        Button::new("b-loading")
                            .label("加载中")
                            .small()
                            .loading(self.loading)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.loading = true;
                                this.log("[手动] 按钮 loading=true（2.5s 后自动恢复）", cx);
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_millis(2500))
                                        .await;
                                    this.update(cx, |this, cx| {
                                        this.loading = false;
                                        this.log("[手动] 按钮 loading=false", cx);
                                    })
                                    .ok();
                                })
                                .detach();
                            })),
                    ),
            )
            // 表格验证区（自动验证会检查 DataTable 是否能正常构建渲染）
            .child(
                div()
                    .h_48()
                    .flex_shrink_0()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded_md()
                    .overflow_hidden()
                    .child(DataTable::new(&self.table)),
            )
            // 日志区
            .child(
                div()
                    .flex_1()
                    .min_h_16()
                    .overflow_y_scrollbar()
                    .p_2()
                    .rounded_md()
                    .bg(cx.theme().muted)
                    .text_size(px(12.))
                    .child(Label::new(log_text)),
            )
    }
}

// ---------------------------------------------------------------------------
// 自动验证序列
// ---------------------------------------------------------------------------

/// 自动验证序列所需的两类句柄：
/// - `view`：主视图弱引用（open_window 会把根视图包成 Root，无法 downcast，
///   只能持有构造时返回的实体本身）
/// - `window`：弱类型窗口句柄（更新窗口标题用，根视图类型为 Root，恰好匹配）
#[derive(Clone)]
struct SpikeHandles {
    view: gpui_kit::WeakEntity<SpikeView>,
    window: gpui_kit::AnyWindowHandle,
}

/// 更新主视图并执行一段验证逻辑；失败（窗口已关）返回 false
async fn check(
    h: &SpikeHandles,
    cx: &mut AsyncApp,
    run: impl FnOnce(&mut SpikeView, &mut Window, &mut Context<SpikeView>) + 'static,
) -> bool {
    h.view.update_in(cx, run).is_ok()
}

/// 等待指定毫秒
async fn wait(ms: u64, cx: &mut AsyncApp) {
    cx.background_executor()
        .timer(std::time::Duration::from_millis(ms))
        .await;
}

/// 程序入口：初始化组件库与图标资源，打开主窗口，启动自动验证序列
fn main() {
    gpui_kit::application()
        .with_assets(Assets) // 内嵌 Lucide 图标（Button loading spinner 等依赖）
        .run(|cx| {
            gpui_kit::init(cx);
            // 初始暗色主题，后续自动验证会切 Light 再切回，验证 Theme::change
            Theme::change(ThemeMode::Dark, None, cx);

            let (any_handle, view) = gpui_kit::open_window(
                WindowOptions {
                    titlebar: Some(gpui_kit::TitlebarOptions {
                        title: Some(SharedString::from("gpui-kit Spike")),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    let table = cx.new(|cx| {
                        TableState::new(SpikeTableDelegate, window, cx)
                    });
                    cx.new(|_| SpikeView {
                        table,
                        log: Vec::new(),
                        loading: false,
                        dark: true,
                        rfd_rx: None,
                    })
                },
            )
            .expect("打开主窗口失败");

            // open_window 把根视图包成 Root，AnyWindowHandle.downcast::<SpikeView>
            // 会失败；改为持有构造时返回的视图实体 + 弱类型窗口句柄
            let handles = SpikeHandles {
                view: view.downgrade(),
                window: any_handle,
            };

            spawn_auto_checks(handles, cx);
        });
}

/// 自动验证序列：窗口打开后每 1.5 秒执行一项，结果写日志与窗口标题
fn spawn_auto_checks(handles: SpikeHandles, cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut results: Vec<String> = Vec::new();
        // 给窗口渲染留出初始化时间
        wait(1500, cx).await;

        // 1. TableView/DataTable 构建与渲染：render 已跑数帧未 panic 即视为可用
        if check(&handles, cx, |v, _, cx| {
            v.log("[自动 1] TableView: TableState+DataTable 已渲染，表头按钮 Popover 视觉待人工", cx)
        })
        .await
        {
            results.push("TableView=OK(视觉待人工)".into());
        }

        // 2. Toast：push_notification 执行无 panic 即成功
        wait(1500, cx).await;
        if check(&handles, cx, |v, window, cx| {
            window.push_notification(Notification::info("[自动 2] Toast 推送成功"), cx);
            v.log("[自动 2] Toast: 已推送，屏幕右上应出现通知", cx);
        })
        .await
        {
            results.push("Toast=OK".into());
        }

        // 3. 模态 Dialog：open_dialog 执行无 panic 即成功
        wait(1500, cx).await;
        if check(&handles, cx, |v, window, cx| {
            window.open_dialog(cx, |dialog, _, _| {
                dialog
                    .title("自动验证 Dialog")
                    .child(div().p_4().child(Label::new("[自动 3] 模态 Dialog 弹出成功")))
            });
            v.log("[自动 3] Dialog: 已打开", cx);
        })
        .await
        {
            results.push("Dialog=OK".into());
        }

        // 4. cx.open_window 第二窗口：返回 Ok 即 API 成功
        wait(1500, cx).await;
        let second = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                cx.new(|_| SecondWindowView)
            })
            .map(|_| ())
        });
        let second_ok = second.is_ok();
        if check(&handles, cx, move |v, _, cx| {
            v.log(
                if second_ok {
                    "[自动 4] open_window: 第二窗口已打开（可关闭它）"
                } else {
                    "[自动 4] open_window: 失败"
                },
                cx,
            );
        })
        .await
        {
            results.push(format!("OpenWindow={}", if second_ok { "OK" } else { "FAIL" }));
        }

        // 5. rfd：不自动弹窗（会阻塞验证序列），标记待人工
        wait(1500, cx).await;
        if check(&handles, cx, |v, _, cx| {
            v.log("[自动 5] rfd: 略过自动弹窗，请点「rfd 文件框」按钮人工验证", cx)
        })
        .await
        {
            results.push("rfd=待人工".into());
        }

        // 6. 主题切换：Dark -> Light -> Dark 各执行一次，并断言两个方向都生效
        wait(1500, cx).await;
        let theme_ok = cx.update(|cx| {
            Theme::change(ThemeMode::Light, None, cx);
            let light_ok = Theme::global(cx).mode == ThemeMode::Light;
            Theme::change(ThemeMode::Dark, None, cx);
            let dark_ok = Theme::global(cx).mode == ThemeMode::Dark;
            // 完整往返断言：切到 Light 成功且切回 Dark 成功
            light_ok && dark_ok
        });
        if check(&handles, cx, move |v, window, cx| {
            v.log(
                if theme_ok {
                    "[自动 6] 主题切换: Dark→Light→Dark 往返成功（刚刚应看到界面闪烁变亮）"
                } else {
                    "[自动 6] 主题切换: 失败"
                },
                cx,
            );
            window.set_window_title("gpui-kit Spike — 主题刚完成一次往返切换");
        })
        .await
        {
            results.push(format!("Theme={}", if theme_ok { "OK" } else { "FAIL" }));
        }

        // 7. 按钮 loading：状态驱动，置 true 后 1 秒恢复
        wait(1500, cx).await;
        if check(&handles, cx, |v, _, cx| {
            v.loading = true;
            v.log("[自动 7] 按钮 loading=true（1s 后恢复），旋转动画待人工确认", cx);
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1000))
                    .await;
                this.update(cx, |this, cx| {
                    this.loading = false;
                    this.log("[自动 7] 按钮 loading 已恢复", cx);
                })
                .ok();
            })
            .detach();
        })
        .await
        {
            results.push("Loading=OK(动画待人工)".into());
        }

        // 汇总写入窗口标题
        let summary = results.join(" | ");
        let _ = cx.update(|cx| {
            let _ = handles.view.update_in(cx, |v, window, cx| {
                v.log(format!("[完成] 全部自动验证执行完毕：{summary}"), cx);
                window.set_window_title("Spike 完成");
            });
        });
        // 标题放汇总更直观：再补一次完整标题
        let _ = cx.update(|cx| {
            let _ = handles.window.update(cx, |_, window, _| {
                window.set_window_title(&format!("Spike: {summary}"));
            });
        });
    })
    .detach();
}

/// 第二窗口的极简视图，仅验证 open_window 能力
struct SecondWindowView;

impl Render for SecondWindowView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(Label::new("这是 cx.open_window 打开的第二窗口"))
    }
}
