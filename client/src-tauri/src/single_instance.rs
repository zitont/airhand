//! 单实例：不产生任何文件。
//!
//! * Windows：命名互斥量（内核对象）；
//! * Linux：抽象命名空间的 Unix 套接字（只存在于内核中，进程退出自动释放，不会留下锁文件）；
//! * macOS：在 bootstrap 服务里登记一个 Mach 端口名（`CFMessagePort`），同样只在内核 / launchd 里，
//!   进程退出时端口失效、名字自动注销。
//!
//! 已经有一个在运行时再打开 Airhand（双击图标、开始菜单），新启动的这个请正在运行的那个打开控制台（[`activate_running`]），
//! 然后退出；正在运行的那个由 [`Guard::on_activate`] 等着这个请求：
//! * Windows：命名事件 `Local\Airhand.Activate`（每个会话一个，和互斥量一样）；
//! * Linux：连一下占着名字的那个 Unix 套接字；
//! * macOS：不用管。系统不会再启动一个同样的 App，而是通知正在运行的那个（`RunEvent::Reopen`，见 `crate::run`）。

pub struct Guard {
    /// Windows：命名互斥量的句柄。存成整数，好交给别的线程提前放开（见 [`Guard::release`]）
    #[cfg(windows)]
    handle: usize,
    #[cfg(target_os = "linux")]
    socket: Option<std::os::unix::net::UnixListener>,
    #[cfg(target_os = "macos")]
    _port: Option<objc2_core_foundation::CFRetained<objc2_core_foundation::CFMessagePort>>,
}

#[cfg(windows)]
pub fn acquire() -> Option<Guard> {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::w;

    unsafe {
        let handle = CreateMutexW(None, true, w!("Local\\Airhand.SingleInstance")).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return None;
        }
        Some(Guard {
            handle: handle.0 as usize,
        })
    }
}

#[cfg(windows)]
impl Guard {
    /// 提前放开（关掉互斥量的句柄），不等进程退出。仅为当前用户安装的那一份给为所有用户安装的那份让开时用：
    /// 它还在问用户要不要卸载自己，这时为所有用户安装的那份托盘就得能打开了（见 `crate::watch_service_installed`）
    pub fn release(self) {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        let _ = unsafe { CloseHandle(HANDLE(self.handle as _)) };
    }

    /// 等着再次打开 Airhand 的请求（见 [`activate_running`]），每来一次调用一次 `f`（在单独的线程上）
    pub fn on_activate(&self, f: impl Fn() + Send + 'static) {
        use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
        // 自动复位：一次请求打开一次
        let event = match unsafe { CreateEventW(None, false, false, ACTIVATE_EVENT) } {
            Ok(h) => h,
            Err(e) => {
                tracing::warn!("can't create the activate event: {e}");
                return;
            }
        };
        // HANDLE 不能跨线程传递，传它的值；事件一直留到进程退出
        let raw = event.0 as usize;
        std::thread::spawn(move || {
            while unsafe { WaitForSingleObject(HANDLE(raw as _), INFINITE) } == WAIT_OBJECT_0 {
                f();
            }
        });
    }
}

#[cfg(windows)]
const ACTIVATE_EVENT: windows::core::PCWSTR = windows::core::w!("Local\\Airhand.Activate");

/// 已经有一个在运行（[`acquire`] 返回了 `None`）：请它打开控制台
#[cfg(windows)]
pub fn activate_running() {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
    unsafe {
        match OpenEventW(EVENT_MODIFY_STATE, false, ACTIVATE_EVENT) {
            Ok(event) => {
                let _ = SetEvent(event);
                let _ = CloseHandle(event);
            }
            // 正在运行的那个还没开始等（刚启动），或者是不认识这个请求的旧版本
            Err(e) => tracing::debug!("can't reach the running Airhand: {e}"),
        }
    }
}

#[cfg(target_os = "linux")]
pub fn acquire() -> Option<Guard> {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixListener};

    let socket = match SocketAddr::from_abstract_name(socket_name())
        .and_then(|a| UnixListener::bind_addr(&a))
    {
        Ok(s) => Some(s),
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => return None,
        Err(e) => {
            // 无法判断时允许运行
            tracing::warn!("single-instance check failed: {e}");
            None
        }
    };
    Some(Guard { socket })
}

/// 占着的套接字名字：每个用户一个实例
#[cfg(target_os = "linux")]
fn socket_name() -> String {
    format!("airhand.single-instance.{}", unsafe { libc::getuid() })
}

#[cfg(target_os = "linux")]
impl Guard {
    /// 等着再次打开 Airhand 的请求（见 [`activate_running`]）：有人连上来就调用一次 `f`（在单独的线程上）
    pub fn on_activate(&self, f: impl Fn() + Send + 'static) {
        let Some(listener) = self.socket.as_ref().and_then(|s| s.try_clone().ok()) else {
            return;
        };
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                // 连上就算请求，什么也不用读
                if conn.is_ok() {
                    f();
                }
            }
        });
    }
}

/// 已经有一个在运行（[`acquire`] 返回了 `None`）：请它打开控制台
#[cfg(target_os = "linux")]
pub fn activate_running() {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixStream};
    let r =
        SocketAddr::from_abstract_name(socket_name()).and_then(|a| UnixStream::connect_addr(&a));
    if let Err(e) = r {
        tracing::debug!("can't reach the running Airhand: {e}");
    }
}

#[cfg(target_os = "macos")]
pub fn acquire() -> Option<Guard> {
    use objc2_core_foundation::{CFMessagePort, CFString};

    // 每个用户一个实例（不同用户的 bootstrap 命名空间本来就是分开的，带上 uid 更保险）
    let name = CFString::from_str(&format!("app.airhand.single-instance.{}", unsafe {
        libc::getuid()
    }));
    let running = || CFMessagePort::new_remote(None, Some(&name)).is_some();
    if running() {
        return None;
    }
    // 只占用名字，不处理消息（不加入任何 run loop，回调永远不会被调用）
    unsafe extern "C-unwind" fn ignore(
        _: *mut CFMessagePort,
        _: i32,
        _: *const objc2_core_foundation::CFData,
        _: *mut std::ffi::c_void,
    ) -> *const objc2_core_foundation::CFData {
        std::ptr::null()
    }
    let port = unsafe {
        CFMessagePort::new_local(
            None,
            Some(&name),
            Some(ignore),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if port.is_none() {
        // 两个实例同时启动时，后登记的会失败；其它原因无法判断时允许运行
        if running() {
            return None;
        }
        tracing::warn!("single-instance check failed: can't register the Mach port name");
    }
    Some(Guard { _port: port })
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn acquire() -> Option<Guard> {
    Some(Guard {})
}

/// macOS 由系统通知正在运行的 App（见模块说明）；其它平台没有单实例
#[cfg(not(any(windows, target_os = "linux")))]
impl Guard {
    pub fn on_activate(&self, _f: impl Fn() + Send + 'static) {}
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn activate_running() {}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn only_one_instance() {
        let first =
            super::acquire().expect("第一个实例应该能运行（是不是已经有 Airhand 在运行？）");
        assert!(super::acquire().is_none(), "第二个实例不应该运行");
        drop(first);
        assert!(super::acquire().is_some(), "第一个实例退出后应该可以再运行");
    }
}
