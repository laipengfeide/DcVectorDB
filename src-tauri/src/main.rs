// release 构建使用 Windows GUI 子系统：
// 双击启动时不弹出控制台窗口，stderr 上的警告（如 libpng / 启动日志）也就不会显示。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    dcvectordb_lib::commands::run()
}
