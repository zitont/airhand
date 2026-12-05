//! 局域网直连：不经过中转服务器，直接在同一局域网的被控端和控制端之间建立会话。
//!
//! * [`host`]：被控端监听一个 UDP 端口，接受控制端的连接，读 [`airhand_proto::lan::LanOpen`]，
//!   然后把这连接交给现有的 [`crate::host::serve`]（端到端握手、会话、画面、输入、文件都照旧）；
//! * [`controller`]：控制端连到手动输入的地址，发 `LanOpen`，再调用现有的
//!   [`crate::controller::establish`] 做端到端握手；
//! * [`is_lan_addr`]：哪些来源算局域网（只接受私有地址、链路本地和本机回环）。
//!
//! 局域网连接上没有中转服务器，`session_id` 由控制端随机生成；身份认证仍然由端到端的 Noise 握手负责
//! （配对码、配对过的公钥，见 `airhand_proto::handshake`），TLS 只保护连接本身。

pub mod controller;
pub mod discover;
pub mod host;

use std::net::{IpAddr, SocketAddr};

/// 本机可用的局域网 IPv4 地址（设置页显示、生成二维码用）。不含回环。
pub fn local_addrs() -> Vec<IpAddr> {
    let mut out = Vec::new();
    if let Ok(interfaces) = if_addrs::get_if_addrs() {
        for interface in interfaces {
            if let if_addrs::IfAddr::V4(v4) = interface.addr {
                if v4.ip.is_loopback() || !(v4.ip.is_private() || v4.ip.is_link_local()) {
                    continue;
                }
                let ip = IpAddr::V4(v4.ip);
                if !out.contains(&ip) {
                    out.push(ip);
                }
            }
        }
    }
    out.sort();
    out
}

/// 这个地址是不是局域网里的（私有地址、链路本地、本机回环）。
///
/// 公网地址一律不算：局域网直连默认不对外监听，允许公网来源等于把会话端口暴露到互联网上。
pub fn is_lan_addr(addr: &SocketAddr) -> bool {
    // 双栈监听时 IPv4 连接会显示成 ::ffff:192.168.1.2，先还原成 IPv4 再判断
    let ip = match addr.ip() {
        IpAddr::V4(ip) => IpAddr::V4(ip),
        IpAddr::V6(ip) => ip.to_canonical(),
    };
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || ip.is_unicast_link_local()
                // fc00::/7：唯一本地地址（IPv6 的私有地址）
                || (ip.segments()[0] & 0xfe00) == 0xfc00
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    #[test]
    fn private_and_link_local_addresses_are_lan() {
        for s in [
            "192.168.1.23:48610",
            "10.0.0.1:1",
            "172.16.5.4:1",
            "169.254.10.20:1",
            "127.0.0.1:1",
            "[::1]:1",
            "[fe80::1]:1",
            "[fd00::1]:1",
        ] {
            assert!(is_lan_addr(&addr(s)), "{s}");
        }
    }

    #[test]
    fn public_addresses_are_not_lan() {
        for s in ["8.8.8.8:1", "1.1.1.1:1", "[2001:4860:4860::8888]:1"] {
            assert!(!is_lan_addr(&addr(s)), "{s}");
        }
    }

    #[tokio::test]
    async fn a_lan_session_opens_and_reaches_the_host() {
        use crate::secure::Identity;
        use airhand_proto::SESSION_VERSION;
        use airhand_proto::handshake::ControllerIntro;
        use airhand_proto::session::{ByeReason, QualitySettings};
        use std::time::Duration;
        use tokio::sync::{mpsc, watch};

        let host = host::bind(host::HostOptions {
            port: 0,
            code: 123_456,
        })
        .await
        .unwrap();
        let port = host.local_addr().unwrap().port();
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let (tx, mut rx) = mpsc::channel(1);
        let (_kick_tx, kick) = watch::channel(ByeReason::Kicked);
        let serving = tokio::spawn(host.serve(kick, move |inc| {
            let tx = tx.clone();
            async move {
                let _ = tx.send((inc.session_id, inc.init)).await;
            }
        }));

        let me = Identity::generate();
        let intro = ControllerIntro {
            version: SESSION_VERSION,
            name: "test".into(),
            os: "test".into(),
            settings: QualitySettings::default(),
            audio: false,
            view: Vec::new(),
            privacy: false,
        };
        let link = tokio::time::timeout(
            Duration::from_secs(10),
            controller::open(controller::ConnectOptions {
                addr,
                code: 123_456,
                me: &me,
                host_key: None,
                pairing: None,
                intro,
            }),
        )
        .await
        .expect("the LAN link timed out")
        .unwrap();

        let (session_id, init) = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("the host session timed out")
            .unwrap();
        assert_eq!(session_id, link.session_id);
        assert!(
            !init.is_empty(),
            "the host got the handshake's first message"
        );

        drop(link);
        serving.abort();
    }

    #[tokio::test]
    async fn an_incompatible_version_is_refused() {
        use crate::direct::tls::{self, Cert};
        use crate::wire::{read_frame, write_frame};
        use airhand_proto::lan::{LAN_VERSION, LanOpen, LanReply, LanResult, MAX_MSG};
        use airhand_proto::session::ByeReason;
        use quinn::{Endpoint, EndpointConfig, TokioRuntime};
        use std::sync::Arc;
        use std::time::Duration;
        use tokio::sync::watch;

        let host = host::bind(host::HostOptions { port: 0, code: 1 })
            .await
            .unwrap();
        let port = host.local_addr().unwrap().port();
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let (_kick_tx, kick) = watch::channel(ByeReason::Kicked);
        let serving = tokio::spawn(host.serve(kick, |_inc| async {}));

        let cert = Cert::generate().unwrap();
        let config = tls::client_config_any(&cert, airhand_proto::LAN_ALPN).unwrap();
        let endpoint = Endpoint::new(
            EndpointConfig::default(),
            None,
            crate::udp::bind(SocketAddr::from(([0, 0, 0, 0], 0)), false).unwrap(),
            Arc::new(TokioRuntime),
        )
        .unwrap();
        let conn = tokio::time::timeout(
            Duration::from_secs(10),
            endpoint
                .connect_with(config, addr, tls::SERVER_NAME)
                .unwrap(),
        )
        .await
        .expect("the LAN connection timed out")
        .unwrap();
        let (mut send, mut recv) = tokio::time::timeout(Duration::from_secs(10), conn.open_bi())
            .await
            .expect("opening the LAN stream timed out")
            .unwrap();
        write_frame(
            &mut send,
            &airhand_proto::framing::to_vec(&LanOpen {
                version: LAN_VERSION + 1,
                session_id: 7,
                init: Vec::new(),
            }),
        )
        .await
        .unwrap();
        let mut buf = Vec::new();
        assert!(read_frame(&mut recv, MAX_MSG, &mut buf).await.unwrap());
        let reply: LanReply = airhand_proto::framing::decode_known(&buf).unwrap();
        assert_eq!(reply.result, LanResult::Incompatible);

        conn.close(0u32.into(), b"done");
        serving.abort();
    }
}
#[cfg(test)]
mod session_tests {
    use super::*;
    use crate::host::{Acks, Flows, Gate, Platform, Request, Start, serve};
    use crate::secure::Identity;
    use airhand_proto::SESSION_VERSION;
    use airhand_proto::handshake::{ControllerIntro, PublicKey};
    use airhand_proto::session::{ByeReason, QualitySettings};
    use anyhow::Result;
    use std::future::Future;
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::sync::watch;

    struct TestGate(Identity);

    impl Gate for TestGate {
        fn identity(&self) -> Identity {
            self.0.clone()
        }

        fn is_known(&self, _key: &PublicKey) -> bool {
            true
        }
    }

    struct TestPlatform;

    impl Platform for TestPlatform {
        type Event = ();

        fn acks(&self) -> Arc<dyn Acks> {
            Arc::new(Flows::default())
        }

        fn start(&mut self, _start: Start) -> impl Future<Output = Result<()>> + Send {
            async { Ok(()) }
        }

        fn request(&mut self, _req: Request) -> impl Future<Output = Result<()>> + Send {
            async { Ok(()) }
        }

        fn next_event(&mut self) -> impl Future<Output = ()> + Send {
            std::future::pending()
        }

        fn event(&mut self, _event: ()) -> impl Future<Output = Result<()>> + Send {
            async { Ok(()) }
        }

        fn stop(self) -> impl Future<Output = ()> + Send {
            async {}
        }
    }

    #[tokio::test]
    async fn a_lan_noise_handshake_establishes_a_session() {
        let host_identity = Identity::generate();
        let host_key = *host_identity.public();
        let host = host::bind(host::HostOptions {
            port: 0,
            code: 654_321,
        })
        .await
        .unwrap();
        let port = host.local_addr().unwrap().port();
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let (_kick_tx, kick) = watch::channel(ByeReason::Kicked);
        let gate = Arc::new(TestGate(host_identity));
        let serving = tokio::spawn(host.serve(kick, move |inc| {
            let gate = gate.clone();
            async move {
                let _ = serve(inc, &*gate, 8, 8, |_, _| TestPlatform).await;
            }
        }));

        let me = Identity::generate();
        let intro = ControllerIntro {
            version: SESSION_VERSION,
            name: "test".into(),
            os: "test".into(),
            settings: QualitySettings::default(),
            audio: false,
            view: Vec::new(),
            privacy: false,
        };
        let link = tokio::time::timeout(
            Duration::from_secs(10),
            controller::open(controller::ConnectOptions {
                addr,
                code: 654_321,
                me: &me,
                host_key: Some(host_key),
                pairing: None,
                intro,
            }),
        )
        .await
        .expect("the LAN link timed out")
        .unwrap();
        let id = link.session_id;
        let session = tokio::time::timeout(Duration::from_secs(10), link.establish())
            .await
            .expect("the LAN handshake timed out")
            .unwrap();
        assert_eq!(session.established.session_id, id);
        assert_eq!(session.established.peer, host_key);
        assert!(!session.established.safety.is_empty());

        serving.abort();
    }
}
