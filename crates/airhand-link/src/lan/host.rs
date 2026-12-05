//! 被控端的局域网监听：绑定一个 UDP 端口，接受控制端的连接，把连接交给现有的会话层。
//!
//! 每个连接先读一条 [`airhand_proto::lan::LanOpen`]，回一条 `LanReply`，然后构造
//! [`crate::host::Incoming`]（`direct = None`：已经在局域网里，不需要再打洞）并调用
//! [`crate::host::serve`]。之后端到端握手、配对、画面、输入、文件都走现有的代码。

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;

use airhand_proto::LAN_ALPN;
use airhand_proto::framing;
use airhand_proto::lan::{DEFAULT_PORT, LAN_VERSION, LanOpen, LanReply, LanResult, MAX_MSG};
use airhand_proto::session::ByeReason;
use airhand_proto::signal::Peer;
use anyhow::{Context, Result};
use quinn::{Endpoint, EndpointConfig, SendStream, TokioRuntime};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tracing::{debug, info, warn};

use crate::direct::tls::{self, Cert};
use crate::host::Incoming;
use crate::lan::is_lan_addr;
use crate::lanes::Router;
use crate::wire::{read_frame, write_frame};

/// 被控端监听时用的设置
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostOptions {
    /// 监听端口；0 表示由系统分配（测试用），实际端口见 [`Host::local_addr`]
    pub port: u16,
    /// 局域网会话码（第一次配对时算进 SPAKE2 的密码，不广播）
    pub code: u32,
}

impl Default for HostOptions {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            code: 0,
        }
    }
}

/// 绑定好、还没开始接受的局域网被控端
pub struct Host {
    endpoint: Endpoint,
    code: u32,
}

impl Host {
    /// 实际的监听地址（端口 0 时是系统分配的那个）
    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.endpoint.local_addr()
    }

    /// 一直接受连接，直到这个 future 被丢掉。`session` 和 [`crate::host::run`] 的一样：
    /// 拿到一个 [`Incoming`] 就开始一个会话（通常就是 [`serve`]）。
    ///
    /// `kick`：本机用户断开所有控制端时改变它的值，会话会发 `Bye` 再结束（见 [`crate::host::HostCmd`]）。
    pub async fn serve<S, F>(self, kick: watch::Receiver<ByeReason>, session: S)
    where
        S: Fn(Incoming) -> F + Send + Sync + 'static,
        F: Future<Output = ()> + Send + 'static,
    {
        let session = Arc::new(session);
        let mut sessions: JoinSet<()> = JoinSet::new();
        loop {
            tokio::select! {
                incoming = self.endpoint.accept() => {
                    let Some(incoming) = incoming else { break };
                    let conn = match incoming.await {
                        Ok(conn) => conn,
                        Err(e) => {
                            debug!("a LAN connection failed to arrive: {e}");
                            continue;
                        }
                    };
                    let kick = kick.clone();
                    let session = session.clone();
                    let code = self.code;
                    sessions.spawn(async move {
                        if let Err(e) = handle(conn, code, kick, session).await {
                            debug!("a LAN session ended: {e:#}");
                        }
                    });
                }
                Some(done) = sessions.join_next(), if !sessions.is_empty() => {
                    if let Err(e) = done {
                        warn!("a LAN session task failed: {e}");
                    }
                }
            }
        }
    }
}

/// 绑定局域网端口。优先双栈的 `[::]`（同时收 IPv4 和 IPv6），系统不支持时退回 `0.0.0.0`。
pub async fn bind(opts: HostOptions) -> Result<Host> {
    let cert = Cert::generate()?;
    let socket = bind_socket(opts.port)?;
    let server = tls::server_config_alpn(&cert, LAN_ALPN)?;
    let endpoint = Endpoint::new(
        EndpointConfig::default(),
        Some(server),
        socket,
        Arc::new(TokioRuntime),
    )
    .context("can't create the LAN endpoint")?;
    info!(
        port = opts.port,
        addr = %endpoint.local_addr()?,
        "LAN host listening"
    );
    Ok(Host {
        endpoint,
        code: opts.code,
    })
}

fn bind_socket(port: u16) -> Result<std::net::UdpSocket> {
    let socket = match crate::udp::bind(SocketAddr::from(([0u16; 8], port)), true) {
        Ok(s) => s,
        Err(e) => {
            debug!("can't listen on IPv6 for LAN sessions ({e:#}), using IPv4 only");
            crate::udp::bind(SocketAddr::from(([0, 0, 0, 0], port)), false)
                .context("can't bind the LAN port")?
        }
    };
    // quinn 要非阻塞的 socket；crate::udp::bind 只负责缓冲区大小
    socket.set_nonblocking(true)?;
    Ok(socket)
}

/// 一个控制端连上来了：读 `LanOpen`，回 `LanReply`，然后把连接交给会话层
async fn handle<S, F>(
    conn: quinn::Connection,
    code: u32,
    kick: watch::Receiver<ByeReason>,
    session: Arc<S>,
) -> Result<()>
where
    S: Fn(Incoming) -> F + Send + Sync + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    let remote = conn.remote_address();
    if !is_lan_addr(&remote) {
        warn!(%remote, "refused a LAN session from outside the local network");
        conn.close(0u32.into(), b"not a LAN address");
        return Ok(());
    }
    let (mut send, mut recv) = match conn.accept_bi().await {
        Ok(pair) => pair,
        Err(e) => {
            debug!(%remote, "the controller didn't open the LAN stream: {e}");
            return Ok(());
        }
    };
    let mut buf = Vec::new();
    if !read_frame(&mut recv, MAX_MSG, &mut buf).await? {
        debug!(%remote, "the controller closed the LAN stream before LanOpen");
        return Ok(());
    }
    let open: LanOpen = framing::decode_known(&buf).context("bad LanOpen")?;
    if open.version != LAN_VERSION {
        debug!(%remote, version = open.version, "incompatible LAN version");
        reply(&mut send, LanResult::Incompatible).await?;
        wait_for_close(&conn).await;
        return Ok(());
    }
    if open.session_id == 0 {
        reply(&mut send, LanResult::Refused).await?;
        wait_for_close(&conn).await;
        return Ok(());
    }
    let (router, router_task) = Router::start(&conn);
    reply(&mut send, LanResult::Accepted).await?;
    info!(%remote, session_id = open.session_id, "a LAN session opened");
    let incoming = Incoming {
        conn: conn.clone(),
        router,
        session_id: open.session_id,
        init: open.init,
        code,
        peer: Peer {
            name: String::new(),
            ip: remote.ip(),
        },
        kick,
        direct: None,
        file_limit: None,
    };
    (session)(incoming).await;
    drop(router_task);
    Ok(())
}

async fn reply(send: &mut SendStream, result: LanResult) -> Result<()> {
    let reply = LanReply {
        version: LAN_VERSION,
        result,
    };
    write_frame(send, &framing::to_vec(&reply)).await?;
    let _ = send.finish();
    Ok(())
}
/// 拒绝之后先等对端把 `LanReply` 读完再放手：这边最后一个连接的引用 drop 时连接会关，
/// 对端可能还没读到回复（见测试里的版本不兼容）。
async fn wait_for_close(conn: &quinn::Connection) {
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), conn.closed()).await;
}
