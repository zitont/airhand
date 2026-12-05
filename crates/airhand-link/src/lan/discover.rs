//! 局域网自动发现：被控端每 2 秒发一条 UDP 广播，控制端收集。
//!
//! 广播只带设备名、系统、局域网端口和 Noise 公钥，不带配对码；连接仍然要端到端握手。
//! 用 UDP 广播而不是 mDNS：不依赖系统服务，桌面三端都能用；移动端由平台的发现 API 负责
//! （Android 的 NsdManager、iOS 的 NWBrowser，P5）。

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use airhand_proto::framing;
use airhand_proto::lan::{BEACON_EVERY_MS, BEACON_EXPIRE_MS, BEACON_PORT, LAN_VERSION, LanBeacon};
use anyhow::{Context, Result};
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use crate::lan::is_lan_addr;

/// 发现到的一台设备
#[derive(Debug, Clone)]
pub struct LanDevice {
    pub name: String,
    pub os: String,
    /// 连接地址：广播来源的 IP + 广播里的局域网端口
    pub addr: SocketAddr,
    /// 被控端的 Noise 公钥（配对时核对身份用）
    pub key: [u8; 32],
    seen: Instant,
}

/// 被控端：一直广播，直到任务被中止
pub async fn publish(name: String, os: String, port: u16, key: [u8; 32]) -> Result<()> {
    let socket = UdpSocket::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)))
        .await
        .context("can't bind the LAN beacon socket")?;
    socket
        .set_broadcast(true)
        .context("can't enable LAN broadcast")?;
    let targets = targets();
    let every = Duration::from_millis(BEACON_EVERY_MS);
    let mut seq = 0u64;
    loop {
        let beacon = LanBeacon {
            version: LAN_VERSION,
            port,
            name: name.clone(),
            os: os.clone(),
            key: key.to_vec(),
            seq,
        };
        seq = seq.wrapping_add(1);
        let payload = framing::to_vec(&beacon);
        for target in &targets {
            if let Err(e) = socket.send_to(&payload, target).await {
                debug!(%target, "can't send a LAN beacon: {e}");
            }
        }
        tokio::time::sleep(every).await;
    }
}

/// 控制端：收集局域网广播，按被控端公钥去重
pub struct LanDevices {
    devices: Arc<Mutex<HashMap<[u8; 32], LanDevice>>>,
    task: JoinHandle<()>,
}

impl LanDevices {
    /// 绑定 [`BEACON_PORT`] 开始收广播。端口已被别的程序占用时返回错误（自动发现停用，手动 IP 还能用）
    pub async fn start() -> Result<Self> {
        let socket = UdpSocket::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, BEACON_PORT)))
            .await
            .with_context(|| format!("can't listen for LAN beacons on UDP {BEACON_PORT}"))?;
        let devices = Arc::new(Mutex::new(HashMap::new()));
        let task = tokio::spawn(receive(socket, devices.clone()));
        Ok(Self { devices, task })
    }

    /// 现在还在广播的设备（超过 [`BEACON_EXPIRE_MS`] 没再看到的去掉），按名字排序
    pub fn snapshot(&self) -> Vec<LanDevice> {
        let now = Instant::now();
        let mut devices = self.devices.lock().unwrap_or_else(|e| e.into_inner());
        devices
            .retain(|_, d| now.duration_since(d.seen) <= Duration::from_millis(BEACON_EXPIRE_MS));
        let mut out: Vec<LanDevice> = devices.values().cloned().collect();
        out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.addr.cmp(&b.addr)));
        out
    }
}

impl Drop for LanDevices {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn receive(socket: UdpSocket, devices: Arc<Mutex<HashMap<[u8; 32], LanDevice>>>) {
    let mut buf = vec![0u8; 4096];
    loop {
        let (n, from) = match socket.recv_from(&mut buf).await {
            Ok(v) => v,
            Err(e) => {
                warn!("can't receive LAN beacons: {e}");
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        // 只信局域网来源：公网上的伪造广播不能把设备塞进列表
        if !is_lan_addr(&from) {
            continue;
        }
        let beacon: LanBeacon = match framing::decode_known(&buf[..n]) {
            Ok(b) => b,
            Err(e) => {
                debug!(%from, "ignoring a bad LAN beacon: {e}");
                continue;
            }
        };
        if beacon.version != LAN_VERSION || beacon.port == 0 {
            continue;
        }
        let Ok(key) = <[u8; 32]>::try_from(beacon.key.as_slice()) else {
            continue;
        };
        let device = LanDevice {
            name: beacon.name,
            os: beacon.os,
            addr: SocketAddr::new(from.ip(), beacon.port),
            key,
            seen: Instant::now(),
        };
        devices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, device);
    }
}

/// 广播目标：全局广播、本机回环，以及每块 IPv4 网卡的定向广播地址
fn targets() -> Vec<SocketAddr> {
    let mut out = vec![
        SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), BEACON_PORT),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), BEACON_PORT),
    ];
    if let Ok(interfaces) = if_addrs::get_if_addrs() {
        for interface in interfaces {
            if let if_addrs::IfAddr::V4(v4) = interface.addr
                && let Some(broadcast) = v4.broadcast
            {
                out.push(SocketAddr::new(IpAddr::V4(broadcast), BEACON_PORT));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_always_a_broadcast_target() {
        let targets = targets();
        assert!(targets.contains(&SocketAddr::new(
            IpAddr::V4(Ipv4Addr::BROADCAST),
            BEACON_PORT
        )));
        assert!(targets.contains(&SocketAddr::new(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            BEACON_PORT
        )));
    }
}
