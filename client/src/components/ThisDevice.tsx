// 首页"远程协助"页上的"本设备"卡片（桌面版）：本机的控制码、配对码（复制并分享），谁正在控制本机、断开他们。
// 和托盘菜单里的一样，打开 Airhand 就能看到，不用再去托盘里找。状态由 Rust 维护（见 src-tauri/src/lib.rs 的 HostView），
// 托盘菜单里的操作也会更新这里。
import { useEffect, useState } from "react";
import { api, type HostAction, type HostView } from "../lib/api";
import { fmtCode } from "../lib/devices";
import { useT } from "../lib/i18n";
import { problemText } from "../lib/messages";
import { useStore } from "../lib/store";
import { IconCheck, IconCopy, IconEye, IconEyeOff, IconInfo, IconShare, IconShield, IconWarn } from "./Icons";

/** 要再点一次才执行的操作：断开别人、让控制码 / 配对失效都不能撤销 */
const RISKY = new Set<HostAction>(["kickAll", "newCode", "forgetPaired"]);
/** 点了第一下之后等确认的时间 */
const ARM_MS = 4000;

export function useHost(): HostView | null {
  const [host, setHost] = useState<HostView | null>(null);
  useEffect(() => {
    const panel = api.host;
    if (!panel) return;
    let alive = true;
    void panel.status().then((h) => alive && setHost(h));
    const un = panel.onChanged(setHost);
    return () => {
      alive = false;
      un();
    };
  }, []);
  return host;
}

export function ThisDevice() {
  const t = useT();
  const host = useHost();
  const app = useStore((s) => s.app);
  const [armed, setArmed] = useState<HostAction | null>(null);
  const [showPairing, setShowPairing] = useState(false);

  useEffect(() => {
    if (!armed) return;
    const timer = window.setTimeout(() => setArmed(null), ARM_MS);
    return () => clearTimeout(timer);
  }, [armed]);

  if (!host) return null;

  const act = (a: HostAction) => {
    if (RISKY.has(a) && armed !== a) {
      setArmed(a);
      return;
    }
    setArmed(null);
    void api.host?.act(a);
  };
  /** 要确认的按钮：第一下之后变成"再点一次确认" */
  const label = (a: HostAction, text: string) => (armed === a ? t("host.confirmAgain") : text);

  const online = host.unavailable === null && host.server.state === "connected";
  const pending = host.unavailable === "starting" || (host.unavailable === null && host.server.state === "connecting");
  const state = online ? "live" : pending ? "connecting" : "closed";
  const statusText = host.unavailable
    ? t(`host.unavailable.${host.unavailable}`)
    : t(online ? "server.short.connected" : pending ? "server.short.connecting" : "server.short.offline");
  const n = host.controllers.length;

  /** 复制并分享：控制码和配对码一起，对方粘贴进控制码输入框就都填好了（见 ConnectCard 的 setFrom） */
  const shareText =
    host.code && host.pairing && !host.pairingLocked
      ? t("assist.shareText", { code: fmtCode(host.code), pairing: fmtCode(host.pairing) })
      : host.code
        ? t("assist.shareTextCode", { code: fmtCode(host.code) })
        : null;

  return (
    <section className={`card host-card ${n > 0 ? "controlled" : ""}`} aria-label={t("assist.thisDevice")}>
      <div className="card-head">
        <div className="host-title">
          <h2>{t("assist.thisDevice")}</h2>
          {app?.hostname && <span className="muted small">{app.hostname}</span>}
        </div>
        <span className={`host-status ${state}`}>
          <span className={`dot ${state}`} />
          {statusText}
        </span>
      </div>

      <div className="card-body">
        {host.unavailable ? (
          <div className="error-box soft left" role="status">
            <IconInfo size={15} />
            <span>
              {t(`host.unavailableHint.${host.unavailable}`)}
              {host.unavailable === "notRunning" && (
                <button className="text-btn block-btn" onClick={() => act("startService")}>
                  {t("host.startService")}
                </button>
              )}
            </span>
          </div>
        ) : (
          <>
            <div className="host-codes">
              <div className="host-code">
                <span className="host-label">{t("host.code")}</span>
                <span className="host-value">{host.code ? fmtCode(host.code) : "––– –––"}</span>
                <div className="host-actions">
                  <CopyButton text={host.code} />
                  <button
                    className="text-btn"
                    disabled={!host.code}
                    title={t("host.newCodeHint")}
                    onClick={() => act("newCode")}
                  >
                    {label("newCode", t("host.newCode"))}
                  </button>
                </div>
              </div>
              <div className="host-code">
                <span className="host-label">{t("host.pairing")}</span>
                {host.pairingLocked ? (
                  <span className="host-locked">
                    <IconWarn size={14} />
                    {t("host.pairingLocked")}
                  </span>
                ) : (
                  <span className={`host-value ${showPairing ? "" : "masked"}`}>
                    {host.pairing ? (showPairing ? fmtCode(host.pairing) : "••••••") : "––– –––"}
                  </span>
                )}
                <div className="host-actions">
                  {!host.pairingLocked && (
                    <button
                      className="icon-btn subtle"
                      disabled={!host.pairing}
                      title={t(showPairing ? "host.hide" : "host.show")}
                      aria-pressed={showPairing}
                      onClick={() => setShowPairing((v) => !v)}
                    >
                      {showPairing ? <IconEyeOff size={15} /> : <IconEye size={15} />}
                    </button>
                  )}
                  {!host.pairingLocked && <CopyButton text={host.pairing} />}
                  <button className="text-btn" disabled={!host.pairing} onClick={() => act("newPairing")}>
                    {t("host.newPairing")}
                  </button>
                </div>
              </div>
              <ShareButton text={shareText} />
            </div>

            {!online && host.server.state === "disconnected" && (
              <div className="error-box soft left" role="status">
                <span className="dot closed" />
                <span>
                  {problemText(host.server.reason)}
                  <span className="muted small block">{t("server.retryLater")}</span>
                </span>
              </div>
            )}

            {n > 0 ? (
              <div className="host-controlled" role="status">
                <IconShield size={18} />
                <div className="host-controlled-body">
                  <strong>{t("host.controlled", { n })}</strong>
                  <ul>
                    {host.controllers.map((c, i) => (
                      <li key={`${c.ip}-${i}`}>
                        <span className="host-peer">{c.name || t("host.unknownDevice")}</span>
                        <span className="muted"> · {c.ip}</span>
                        {c.safety && (
                          <span className="muted">
                            {" · "}
                            {t("host.safety")} <span className="mono">{c.safety}</span>
                          </span>
                        )}
                      </li>
                    ))}
                  </ul>
                </div>
                <button className="danger-btn small" onClick={() => act("kickAll")}>
                  {label("kickAll", t("host.kickAll"))}
                </button>
              </div>
            ) : (
              <p className="host-idle muted small">
                {t(host.paired > 0 ? "host.idlePaired" : "host.idle", { n: host.paired })}
                {host.paired > 0 && (
                  <button className="text-btn subtle" onClick={() => act("forgetPaired")}>
                    {label("forgetPaired", t("host.forgetPaired", { n: host.paired }))}
                  </button>
                )}
              </p>
            )}
          </>
        )}
      </div>
    </section>
  );
}

/** 复制并分享：复制之后短暂显示"已复制" */
function ShareButton({ text }: { text: string | null }) {
  const t = useT();
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!done) return;
    const timer = window.setTimeout(() => setDone(false), 1500);
    return () => clearTimeout(timer);
  }, [done]);
  return (
    <button
      className={`outline-btn host-share ${done ? "done" : ""}`}
      disabled={!text}
      onClick={() => text && void navigator.clipboard?.writeText(text).then(() => setDone(true))}
    >
      {done ? <IconCheck size={15} /> : <IconShare size={15} />}
      <span>{t(done ? "host.copied" : "assist.share")}</span>
    </button>
  );
}

/** 复制按钮：复制之后短暂显示一个勾 */
function CopyButton({ text }: { text: string | null }) {
  const t = useT();
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!done) return;
    const timer = window.setTimeout(() => setDone(false), 1500);
    return () => clearTimeout(timer);
  }, [done]);
  return (
    <button
      className="icon-btn subtle"
      disabled={!text}
      title={t(done ? "host.copied" : "host.copy")}
      onClick={() => text && void navigator.clipboard?.writeText(text).then(() => setDone(true))}
    >
      {done ? <IconCheck size={14} /> : <IconCopy size={14} />}
    </button>
  );
}
