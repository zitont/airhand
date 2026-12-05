//! 局域网直连的引导消息：不经过中转服务器时的第一条请求和回答。
//!
//! 控制端连上被控端的局域网端口之后，在一条 QUIC 双向流上发 [`LanOpen`]（长度前缀见 [`crate::framing`]），
//! 被控端回 [`LanReply`]。之后就在这条连接上做端到端握手（[`crate::handshake`]）和现有的会话协议，
//! 不需要信令服务器分配 `session_id`。
//!
//! 这些消息只在局域网连接上出现，和 [`crate::signal`] 的信令版本、[`crate::SESSION_VERSION`] 都无关；
//! 两端的版本只由 [`LAN_VERSION`] 校验。

use minicbor::{Decode, Encode};

use crate::cbor::open_enum;

/// 局域网引导格式版本。和控制端一致才继续；不一致回 [`LanResult::Incompatible`]。
pub const LAN_VERSION: u16 = 1;
/// 默认的局域网 QUIC 端口（UDP）。被占用时被控端可以换一个，并写进广播 / 二维码。
pub const DEFAULT_PORT: u16 = 48610;
/// 自动发现的 UDP 广播端口
pub const BEACON_PORT: u16 = 48611;
/// 被控端每隔这么多毫秒广播一次
pub const BEACON_EVERY_MS: u64 = 2_000;
/// 这么久没有新的广播就从发现的列表里去掉
pub const BEACON_EXPIRE_MS: u64 = 10_000;
/// 手动输入或二维码里的地址字符串长度上限
pub const MAX_ADDR: usize = 64;
/// 引导消息的帧上限：第一条端到端握手也在这条消息里
pub const MAX_MSG: usize = crate::handshake::MAX_MSG + 32;

/// 二维码内容：`airhand://lan?v=1&a=<IP:端口>&p=<配对码>`。
///
/// 控制端扫码后用 `a` 连接、用 `p` 配对；配对码只放在二维码里，不广播。
pub fn qr_url(addr: std::net::SocketAddr, pairing: &str) -> String {
    format!("airhand://lan?v={LAN_VERSION}&a={addr}&p={pairing}")
}

/// 解析 [`qr_url`] 生成的二维码内容：返回地址和配对码；不是本程序的、版本不对、缺字段时为 `None`。
pub fn parse_qr(s: &str) -> Option<(std::net::SocketAddr, String)> {
    let query = s.strip_prefix("airhand://lan?")?;
    let mut version = None;
    let mut addr = None;
    let mut pairing = None;
    for part in query.split('&') {
        let (key, value) = part.split_once('=')?;
        match key {
            "v" => version = value.parse::<u16>().ok(),
            "a" => addr = value.parse::<std::net::SocketAddr>().ok(),
            "p" => pairing = Some(value.to_string()),
            _ => {}
        }
    }
    if version != Some(LAN_VERSION) {
        return None;
    }
    let pairing = pairing?;
    if pairing.len() != 6 || !pairing.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((addr?, pairing))
}

/// 控制端请求打开一个局域网会话。`session_id` 由控制端随机生成（非 0），两端一致即可。
#[derive(Encode, Decode, Debug, Clone, PartialEq, Eq)]
pub struct LanOpen {
    #[n(0)]
    pub version: u16,
    #[n(1)]
    pub session_id: u64,
    /// 端到端握手的第一条消息（`secure::initiate` 的结果）
    #[cbor(n(2), with = "minicbor::bytes")]
    pub init: Vec<u8>,
}

/// 被控端的回答。接受之后两端开始现有的端到端握手。
#[derive(Encode, Decode, Debug, Clone, PartialEq, Eq)]
pub struct LanReply {
    #[n(0)]
    pub version: u16,
    #[n(1)]
    pub result: LanResult,
}

open_enum! {
    /// 被控端接不接受这个局域网会话
    pub enum LanResult {
        Accepted = 0 => "accepted",
        /// 正在连的已经到上限
        Busy = 1 => "busy",
        /// 两端的 [`LAN_VERSION`] 不一致
        Incompatible = 2 => "incompatible",
        /// 这个来源不允许（不是局域网地址、会话 ID 不对……）
        Refused = 3 => "refused",
    }
}

/// 自动发现：被控端每 [`BEACON_EVERY_MS`] 毫秒往 [`BEACON_PORT`] 广播一次。
///
/// 里面没有配对码：广播只用来让控制端知道"局域网里有这么一台设备、它的地址和公钥"，
/// 连接时仍然要端到端握手（第一次要配对码，之后只认这里给的公钥）。
#[derive(Encode, Decode, Debug, Clone, PartialEq, Eq)]
pub struct LanBeacon {
    #[n(0)]
    pub version: u16,
    /// 局域网会话端口（QUIC）
    #[n(1)]
    pub port: u16,
    #[n(2)]
    pub name: String,
    #[n(3)]
    pub os: String,
    /// 被控端的 Noise 公钥（32 字节）
    #[cbor(n(4), with = "minicbor::bytes")]
    pub key: Vec<u8>,
    /// 广播序号（调试用，接收端不依赖它）
    #[n(5)]
    pub seq: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framing;

    #[test]
    fn messages_roundtrip() {
        let open = LanOpen {
            version: LAN_VERSION,
            session_id: 0x0102_0304_0506_0708,
            init: vec![1, 2, 3],
        };
        let wire = framing::to_vec(&open);
        assert_eq!(framing::decode_known::<LanOpen>(&wire).unwrap(), open);

        let reply = LanReply {
            version: LAN_VERSION,
            result: LanResult::Accepted,
        };
        let wire = framing::to_vec(&reply);
        assert_eq!(framing::decode_known::<LanReply>(&wire).unwrap(), reply);
    }

    #[test]
    fn an_unknown_result_is_preserved() {
        let reply = LanReply {
            version: LAN_VERSION,
            result: LanResult::Unknown(42),
        };
        let wire = framing::to_vec(&reply);
        let got: LanReply = framing::decode_known(&wire).unwrap();
        assert_eq!(got.result, LanResult::Unknown(42));
        assert!(!got.result.is_known());
    }

    #[test]
    fn a_beacon_roundtrips() {
        let beacon = LanBeacon {
            version: LAN_VERSION,
            port: DEFAULT_PORT,
            name: "办公室的电脑".into(),
            os: "windows".into(),
            key: vec![7; 32],
            seq: 42,
        };
        let wire = framing::to_vec(&beacon);
        assert_eq!(framing::decode_known::<LanBeacon>(&wire).unwrap(), beacon);
    }

    #[test]
    fn a_qr_url_carries_the_address_and_pairing() {
        let addr = "192.168.1.2:48610".parse().unwrap();
        assert_eq!(
            qr_url(addr, "123456"),
            "airhand://lan?v=1&a=192.168.1.2:48610&p=123456"
        );
    }

    #[test]
    fn a_qr_url_round_trips_and_bad_ones_are_rejected() {
        let addr = "192.168.1.2:48610".parse().unwrap();
        assert_eq!(parse_qr(&qr_url(addr, "123456")), Some((addr, "123456".into())));
        assert_eq!(parse_qr("https://example.com"), None);
        assert_eq!(
            parse_qr("airhand://lan?v=2&a=192.168.1.2:48610&p=123456"),
            None
        );
        assert_eq!(parse_qr("airhand://lan?v=1&a=192.168.1.2:48610&p=12345"), None);
    }
}
