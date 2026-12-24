//! 与具体业务无关的通用工具函数。

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static UUID_SEQ: AtomicU64 = AtomicU64::new(0);

/// 生成 UUID v4 形式的匿名标识字符串。
///
/// 用于接口参数或请求头里的匿名会话 / 设备标识（如有道 `yduuid`、DeepL 的
/// `instance_id` / `session_id`）。
///
/// 注意：这里不引入随机数依赖，只混合当前时间、进程号与自增序号，格式满足
/// UUID v4 但并非加密随机，**不保证强唯一性，不可用于安全或去重场景**；
/// 需要真正的随机 UUID 时应使用专门的 UUID 库。
pub(crate) fn new_anonymous_uuid() -> String {
    use std::fmt::Write as _;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or_default();
    let seq = UUID_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = u64::from(std::process::id());
    let hi = nanos.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ seq.rotate_left(32);
    let lo = (nanos ^ (pid << 32)).rotate_left(13) ^ seq.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&hi.to_le_bytes());
    bytes[8..].copy_from_slice(&lo.to_le_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    let mut out = String::with_capacity(36);
    for (i, byte) in bytes.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn uuid_has_v4_shape() {
        let id = new_anonymous_uuid();
        assert_eq!(id.len(), 36);
        let bytes = id.as_bytes();
        for (i, b) in bytes.iter().enumerate() {
            if matches!(i, 8 | 13 | 18 | 23) {
                assert_eq!(*b, b'-');
            } else {
                assert!(b.is_ascii_hexdigit(), "位置 {i} 不是十六进制字符: {id}");
            }
        }
        assert_eq!(bytes[14], b'4', "版本位应为 4: {id}");
        assert!(
            matches!(bytes[19], b'8' | b'9' | b'a' | b'b'),
            "变体位应为 8-b: {id}"
        );
    }

    #[test]
    fn uuid_is_unique_across_calls() {
        let ids: HashSet<_> = (0..1000).map(|_| new_anonymous_uuid()).collect();
        assert_eq!(ids.len(), 1000);
    }
}
