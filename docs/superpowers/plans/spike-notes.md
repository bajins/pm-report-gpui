# gpui-kit Spike 验证结论（Task 1）

> 环境：Windows 11 / VS Build Tools 就绪 / gpui-kit 0.11.0（gpui-pre 0.3.14、gpui-component 0.11.0）
> 依据：`cargo build` 通过 + `cargo run` 30 秒自动验证序列无 panic；视觉项标注「待人工验证」。
> 后续所有 UI 任务的组件选型以本文档为准。

## 总览

| # | 能力 | 结论 | 组件路径 |
|---|------|------|----------|
| 1 | TableView（delegate 模式 + 自定义 render_th 内嵌按钮弹 Popover） | 可用（视觉待人工） | `gpui_kit::component::table` |
| 2 | Toast（应用内通知） | 可用 | `gpui_kit::component::notification::Notification` + `WindowExt::push_notification` |
| 3 | 模态 Dialog | 可用 | `gpui_kit::component::dialog::Dialog` + `WindowExt::open_dialog` |
| 4 | `cx.open_window` 第二窗口 | 可用 | `gpui_kit::open_window` |
| 5 | rfd 文件对话框 | 可用（待人工点击） | `rfd::FileDialog`（后台线程） |
| 6 | 主题切换 | 可用 | `gpui_kit::component::theme::Theme::change` |
| 7 | 按钮 loading 态 | 可用（动画待人工） | `Button::loading(bool)` |

无任何一点不可行，spec 组件决策无需推翻。

## 1. TableView（数据表格）

- 路径：`gpui_kit::component::table::{Column, TableDelegate, TableState, DataTable}`
- 模式：**delegate 驱动**。实现 `TableDelegate`，用 `TableState::new(delegate, window, cx)` 建实体，渲染用 `DataTable::new(&entity)`。
- 关键 trait 方法：`columns_count`、`rows_count`、`column(col_ix, cx) -> Column`、`render_td`（数据单元格）、`render_th`（**表头单元格，可直接返回任意交互元素**——已验证在其中放 Button+Popover，编译与运行均通过）。
- `Column::new(key, name)` 定义列；支持拖拽排序（`move_column`）、右键菜单（`context_menu`）等默认能力。
- 虚拟滚动内置（大表无忧）。

```rust
struct D;
impl TableDelegate for D {
    fn columns_count(&self, _: &App) -> usize { 2 }
    fn rows_count(&self, _: &App) -> usize { 3 }
    fn column(&self, col_ix: usize, _: &App) -> Column {
        match col_ix { 0 => Column::new("name", "名称"), _ => Column::new("value", "值") }
    }
    fn render_th(&mut self, col_ix: usize, _: &mut Window,
        _: &mut Context<TableState<Self>>) -> impl IntoElement {
        // 可返回 Button / Popover 等任意元素
    }
    fn render_td(&mut self, row_ix: usize, col_ix: usize, _: &mut Window,
        _: &mut Context<TableState<Self>>) -> impl IntoElement { /* ... */ }
}
// 视图中持有：cx.new(|cx| TableState::new(D, window, cx))，渲染 DataTable::new(&table)
```

## 2. Toast / 通知

- 路径：`gpui_kit::component::notification::Notification`；推送走 `gpui_kit::component::WindowExt`（trait 需 `as _` 引入）。
- `Notification::{info, success, warning, error}(msg)` 构造；`window.push_notification(note, cx)` 推送。
- 支持 `title`、`placement`（Anchor）、`autohide`、`system()`（系统级通知）等。
- 注意：**没有独立的「Toast」组件**，gpui-component 的 Toast 即 Notification。

```rust
use gpui_kit::component::WindowExt as _;
window.push_notification(Notification::success("操作成功"), cx);
```

## 3. 模态 Dialog

- 路径：`gpui_kit::component::dialog::{Dialog, AlertDialog}`；`WindowExt::open_dialog(cx, build)`。
- build 闭包：`|dialog, window, cx| dialog.title("...").child(content)`；支持 `max_w`、`centered`、`overlay`、`keyboard` 等。
- `AlertDialog` 有 `ok_text/cancel_text/on_ok/on_cancel` 快捷封装。

```rust
window.open_dialog(cx, |dialog, _, _| {
    dialog.title("标题").child(div().p_4().child(Label::new("内容")))
});
```

## 4. 第二窗口（cx.open_window）

- 路径：`gpui_kit::open_window(options, cx, build) -> Result<(AnyWindowHandle, Entity<V>)>`（便捷函数，内部包 `base::Root`）。
- **坑**：返回的 `AnyWindowHandle` 根视图类型是 `Root`，`downcast::<你的视图>()` 会失败；要更新视图只能持有 build 闭包返回的 `Entity<V>`（或其 downgrade）。
- 更新窗口标题：`window.set_window_title(&str)`（Render 闭包内的 `&mut Window`）或 `AnyWindowHandle::update`。
- 裸 API 为 `cx.open_window(options, |window, cx| view_entity)`。

```rust
let (any_handle, view) = gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
    cx.new(|_| MyView)
})?;
let weak = view.downgrade(); // 后台任务用它 update_in(cx, |v, window, cx| ...)
```

## 5. rfd 文件对话框

- rfd 0.18 独立 crate，与 gpui 无集成冲突。
- Windows 上 `rfd::FileDialog::new().pick_file()` **阻塞调用**；在 `std::thread::spawn` 后台线程调用，结果经 `mpsc::channel` 回传主线程（主线程渲染帧里 `try_recv` 或用 `cx.spawn` 轮询）。`AsyncFileDialog` 亦可（其回调需切回主线程）。
- 本次验证采用 `std::thread` + channel 方案，编译运行通过；真实弹窗与取消路径待人工点击验证。

```rust
let (tx, rx) = mpsc::channel();
std::thread::spawn(move || {
    let picked = rfd::FileDialog::new().pick_file();
    let _ = tx.send(picked.map(|f| f.to_string_lossy().into_owned()));
});
```

## 6. 主题切换

- 路径：`gpui_kit::component::theme::{Theme, ThemeMode}`。
- `Theme::change(ThemeMode::Light /* 或 Dark */, None, cx)`；`Theme::global(cx).mode` 读取验证。往返切换（Dark→Light→Dark）运行通过。
- 主题色读取：`cx.theme().background` 等（`gpui_kit::component::ActiveTheme as _`）。
- 组件在主题变化时自动刷新（内部全局 Theme）。

## 7. 按钮 loading 态

- 路径：`gpui_kit::component::button::Button`。
- 纯状态驱动：`.loading(bool)`，置 true 时按钮显示 spinner 并禁用点击；`.loading_icon(Icon::new(IconName::LoaderCircle))` 可自定义。配合 `cx.spawn` + `background_executor().timer()` 定时恢复。
- 变体：`ButtonVariants as _` 后 `.primary()/.ghost()/.danger()` 等；尺寸 `Sizable as _` 后 `.small()/.xsmall()`。

```rust
Button::new("id").label("提交").loading(self.loading)
    .on_click(cx.listener(|this, _, _, cx| { /* ... */ }))
```

## 8. 通用模式与坑（后续任务必读）

- **入口**：`gpui_kit::application().with_assets(Assets).run(|cx| { gpui_kit::init(cx); ... })`；`Assets` 来自 `gpui_kit::assets`（内嵌 Lucide 图标，Button loading spinner、notification 图标依赖它，**必须 with_assets**）。
- **初始主题**：`gpui_kit::init(cx)` 后默认 Light；`Theme::change(ThemeMode::Dark, None, cx)` 切暗色。
- **导入约定**：`use gpui_kit::*` 拿到 gpui 本体宏/类型（div、px、App、Render、SharedString、Entity、WeakEntity…）；组件在 `gpui_kit::component::<模块>` 下。trait 方法需显式 `as _` 引入：`ActiveTheme`（cx.theme()）、`Sizable`（.small()）、`WindowExt`（push_notification/open_dialog）、`ButtonVariants`、`ScrollableElement`（overflow_y_scrollbar）、`ParentElement`/`Styled`。
- **滚动**：gpui 的 `overflow_y_scroll` 需 `.id()`；gpui-component 的 `ScrollableElement::overflow_y_scrollbar()` 可直接对 Div 用并带滚动条。
- **异步定时**：`cx.spawn(async move |this /* WeakEntity<Self>, cx /* &mut AsyncApp */| { ... })`；`cx.background_executor().timer(Duration).await`；`this.update_in(cx, |v, window, cx|)` 可同时拿 Window。
- **窗口标题**：`window.set_window_title(&str)`。
- **Popover**：`Popover::new(id).trigger(Button).content(|_, _, _| ...)`（content 闭包 3 参：`&mut PopoverState, &mut Window, &mut Context<PopoverState>`）；`.arrow(true)`。
- **ElementId 元组**：`("name", 0usize)` 这类 `(&'static str, usize)` 可作 id。

## 9. 遇到的问题记录

1. `AnyWindowHandle::downcast::<SpikeView>` 失败并 panic——根视图被 `open_window` 包成 `base::Root`；解法见第 4 节。
2. gpui-pre 无 `shared_string` 宏导出（gpui 主仓库旧版有），用 `SharedString::from(...)`。
3. `.overflow_y_scroll()` 在普通 `Div` 上不可用（需 Stateful）；用 gpui-component 的 `ScrollableElement::overflow_y_scrollbar()`。
4. `Popover::content` 闭包是 3 参（含 `&mut PopoverState`），不是 2 参。
5. Windows 构建顺利：VS Build Tools/DirectX 无报错，首次全量编译约数分钟（859 个依赖）。
6. Cargo.toml 中的 arboard/calamine/keyring/rust_decimal/tokio-postgres 等 Task 2+ 才用到，当前 `unused_dependencies` 警告属预期。

## 10. 待人工验证清单（运行 `cargo run` 后）

- 表头第 0 列按钮点击是否弹出带箭头的 Popover。
- Toast 出现在窗口内右上角并有自动隐藏。
- 模态 Dialog 弹层居中、遮罩、可关闭。
- 第二窗口标题与内容正确显示。
- 点「rfd 文件框」按钮：原生文件对话框弹出、选择/取消后日志区输出路径。
- 按钮 loading 的 spinner 旋转动画。
- 主题切换时界面颜色闪烁往返。
- 全部自动项执行完后窗口标题显示 `Spike: ...` 汇总。
