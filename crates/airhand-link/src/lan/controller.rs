//! 控制端的局域网连接：连到手动输入的地址，发 `LanOpen`，再在连接上做现有的端到端握手。
//!
//! 需要先 [`open`]（只建立连接、交换 `LanOpen` / `LanReply`，拿到 [`Link`]），
//! 再 [`Link::establish`] 做 Noise 握手。第二步之后得到的东西和走中转时一样（[`Established`]），
//! 会话的任务可以直接用它（P2 会把这里接到 `ControllerService`）。

use std::net::SocketAddr;
use std::sync::Arc;

use airhand_proto::LAN_ALPN;
use airhand_proto::framing;
use airhand_proto::handshake::{ControllerIntro, PublicKey};
use airhand_proto::lan::{LAN_VERSION, LanOpen, LanReply, LanResult, MAX_MSG};
use anyhow::{Context, Result, bail};
use quinn::{Connection, Endpoint, EndpointConfig, TokioRuntime};
use tracing::debug;

use crate::controller::{Established, establish};
use crate::direct::tls::{self, Cert};
use crate::lan::is_lan_addr;
use crate::lanes::Router;
use crate::secure::{Identity, Initiator, InitiatorParams, initiate};
use crate::tasks::OwnedTask;
use crate::wire::{read_frame, write_frame};

/// 连一个局域网被控端需要的参数
pub struct ConnectOptions<'a> {
    /// 被控端的地址（手动输入的 `IP:端口`，或者发现/二维码里的地址）
    pub addr: SocketAddr,
    /// 局域网会话码：配对时算进 SPAKE2 的密码
    pub code: u32,
    /// 本机的端到端身份
    pub me: &'a Identity,
    /// 之前记下的被控端公钥（已配对）
    pub host_key: Option<PublicKey>,
    /// 用户输入的配对码
    pub pairing: Option<&'a str>,
    /// 本机的介绍（版本、名称、系统、开始时画质……）
    pub intro: ControllerIntro,
}

/// 连接已建立、`LanReply` 已接受，但还没做端到端握手
pub struct Link {
    pub session_id: u64,
    pub reply: LanReply,
    conn: Connection,
    router: Arc<Router>,
    initiator: Initiator,
    router_task: OwnedTask<()>,
    endpoint: Endpoint,
}

impl Link {
    /// 这条局域网连接（调试、发自定义消息用）
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// 在控制通道上做端到端握手（配对 / 已配对），成功后得到和中转一样的会话链路
    pub async fn establish(self) -> Result<Session> {
        let Link {
            session_id,
            reply,
            conn,
            router,
            initiator,
            router_task,
            endpoint,
        } = self;
        let established = establish(&router, &conn, session_id, initiator).await?;
        debug!(session_id, ?reply.result, "the LAN session was established");
        Ok(Session {
            established,
            keep: Keep {
                conn,
                router,
                _router_task: router_task,
                _endpoint: endpoint,
            },
        })
    }
}

/// 局域网会话的资源（连接、Router、endpoint）：要一直活到会话结束。
/// 调用方把它交给会话任务，任务结束时一起丢掉。
pub struct Keep {
    conn: Connection,
    router: Arc<Router>,
    _router_task: OwnedTask<()>,
    _endpoint: Endpoint,
}

impl Keep {
    /// 这条连接（画面、声音、文件都走它）
    pub fn connection(&self) -> &Connection {
        &self.conn
    }
}

/// 局域网会话的链路。丢掉它时连接、Router 任务和 endpoint 一起结束。
pub struct Session {
    pub established: Established,
    keep: Keep,
}

impl Session {
    /// 拆成会话链路和要一起保活到会话结束的资源（见 [`Keep`]）
    pub fn into_parts(self) -> (Established, Keep) {
        (self.established, self.keep)
    }

    /// 会话的 Router（和中转会话用的是同一个类型）
    pub fn router(&self) -> &Arc<Router> {
        &self.keep.router
    }

    /// 这条连接（画面、声音、文件都走它）
    pub fn connection(&self) -> &Connection {
        self.keep.connection()
    }
}

/// 解析手动输入的局域网地址：`IP:端口`，只写 IP 时用默认端口 [`airhand_proto::lan::DEFAULT_PORT`]
pub fn parse_addr(s: &str) -> Result<SocketAddr> {
    let s = s.trim();
    if let Ok(addr) = s.parse::<SocketAddr>() {
        return Ok(addr);
    }
    if let Ok(ip) = s.parse::<std::net::IpAddr>() {
        return Ok(SocketAddr::new(ip, airhand_proto::lan::DEFAULT_PORT));
    }
    bail!("invalid LAN address (use IP:port)")
}

/// 建立一条局域网连接并交换 `LanOpen` / `LanReply`。不做端到端握手（见 [`Link::establish`]）。
pub async fn open(opts: ConnectOptions<'_>) -> Result<Link> {
    if !is_lan_addr(&opts.addr) {
        bail!("only local-network addresses can be used for a LAN session");
    }
    let cert = Cert::generate()?;
    let config = tls::client_config_any(&cert, LAN_ALPN)?;
    let endpoint = endpoint_for(opts.addr)?;
    let conn = endpoint
        .connect_with(config, opts.addr, tls::SERVER_NAME)?
        .await
        .context("can't reach the LAN host")?;

    let (initiator, init) = initiate(InitiatorParams {
        code: opts.code,
        me: opts.me,
        host_key: opts.host_key,
        pairing: opts.pairing,
        intro: &opts.intro,
    })?;
    let session_id = rand::random::<u64>() | 1;
    let (mut send, mut recv) = conn.open_bi().await.context("can't open the LAN stream")?;
    write_frame(
        &mut send,
        &framing::to_vec(&LanOpen {
            version: LAN_VERSION,
            session_id,
            init,
        }),
    )
    .await?;
    let _ = send.finish();

    let mut buf = Vec::new();
    if !read_frame(&mut recv, MAX_MSG, &mut buf).await? {
        bail!("the LAN host closed the connection before replying");
    }
    let reply: LanReply = framing::decode_known(&buf).context("bad LanReply")?;
    if reply.version != LAN_VERSION {
        bail!(
            "the LAN host uses version {}, this client uses {LAN_VERSION}",
            reply.version
        );
    }
    if reply.result != LanResult::Accepted {
        bail!("the LAN host refused the session: {:?}", reply.result);
    }
    let (router, router_task) = Router::start(&conn);
    debug!(session_id, %opts.addr, "LAN link opened");
    Ok(Link {
        session_id,
        reply,
        conn,
        router,
        initiator,
        router_task,
        endpoint,
    })
}

fn endpoint_for(addr: SocketAddr) -> Result<Endpoint> {
    let local = if addr.is_ipv6() {
        SocketAddr::from(([0u16; 8], 0))
    } else {
        SocketAddr::from(([0, 0, 0, 0], 0))
    };
    let socket =
        crate::udp::bind(local, addr.is_ipv6()).context("can't bind the LAN client socket")?;
    socket.set_nonblocking(true)?;
    Endpoint::new(
        EndpointConfig::default(),
        None,
        socket,
        Arc::new(TokioRuntime),
    )
    .context("can't create the LAN client endpoint")
}
