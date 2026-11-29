fn main() {
    src_tauri::export_bindings().expect("导出 TypeScript 绑定失败");
}
