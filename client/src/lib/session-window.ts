// 这个窗口是哪一种（桌面版的主窗口只放首页，每台连着的电脑一个窗口，见 src-tauri/src/session_window.rs）：
// * home：桌面版的主窗口。固定大小、浅色，只有首页；连接时开一个远程画面的窗口（api.sessionWindows）；
// * session：桌面版的远程画面窗口。Rust 在初始化脚本里放了 window.__AIRHAND_SESSION__（控制码、画质、配对码），
//   打开就连这一台；断开后关掉窗口。没有首页；
// * tabs：网页版。和以前一样，首页和会话都在一个页面里，用标签切换。
import { api, type QualitySettings } from "./api";

export interface SessionBoot {
  code: string;
  settings: QualitySettings;
  pairing: string | null;
}

const boot = (globalThis as { __AIRHAND_SESSION__?: SessionBoot }).__AIRHAND_SESSION__;

/** 远程画面窗口要连的那一台（别的窗口是 undefined） */
export const SESSION_BOOT: SessionBoot | undefined =
  boot && typeof boot.code === "string" && /^[1-9]\d{5}$/.test(boot.code) ? boot : undefined;

export type WindowMode = "home" | "session" | "tabs";

export const WINDOW_MODE: WindowMode = SESSION_BOOT ? "session" : api.sessionWindows ? "home" : "tabs";

/** 弹出窗口名字里写着是哪个窗口打开的（Rust 关掉这个窗口时一起关掉它们，见 popout.rs 的 close_owned_by） */
export const POPOUT_OWNER = SESSION_BOOT?.code ?? "main";
