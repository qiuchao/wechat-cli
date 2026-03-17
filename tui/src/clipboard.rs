/// 写入系统剪贴板。
///
/// 优先使用 OSC 52 转义序列，终端模拟器（iTerm2 / macOS Terminal 等）
/// 收到后会写入**本地**剪贴板，天然兼容 SSH 双跳，无需任何额外配置。
///
/// 若终端不支持 OSC 52（罕见），则 fallback 到 pbcopy（macOS 本地）。
pub fn write_to_clipboard(text: &str) {
    write_osc52(text);
}

/// OSC 52：将文本 base64 编码后通过转义序列发给终端
fn write_osc52(text: &str) {
    use std::io::Write;
    let encoded = base64_encode(text.as_bytes());
    // \x1b]52;c;<base64>\x07  —— 'c' 表示写入系统剪贴板
    let seq = format!("\x1b]52;c;{}\x07", encoded);
    let _ = std::io::stdout().write_all(seq.as_bytes());
    let _ = std::io::stdout().flush();
}

/// 最小 base64 编码实现（避免引入额外依赖）
fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 0x3f) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 0x3f) as usize] as char } else { '=' });
    }
    out
}
