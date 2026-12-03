// 本机被控中（桌面版主窗口）：有控制端连着本机时，主窗口只显示这一页（和 UU 一样）——
// 本机的人一眼看到谁在控制、控制了多久，可以断开；控制本机的人也看不到"我的设备"、设置这些。
// 连接时长从主窗口第一次看到这个控制端算起（主窗口是控制中途打开的话从那时算）。
import { useEffect, useState } from "react";
import { api, type HostController, type HostView } from "../lib/api";
import { useT } from "../lib/i18n";
import { IconMonitor, IconShield } from "./Icons";

/** 控制端第一次出现的时间（按 IP、计算机名认；断开之后忘掉） */
const since = new Map<string, number>();
const keyOf = (c: HostController) => `${c.ip}|${c.name}`;

function fmtDuration(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(Math.floor(s / 3600))}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`;
}

export function Controlled({ host }: { host: HostView }) {
  const t = useT();
  const [now, setNow] = useState(Date.now());
  const [armed, setArmed] = useState(false);

  // 记下新出现的控制端，忘掉断开了的
  const keys = new Set(host.controllers.map(keyOf));
  for (const k of keys) if (!since.has(k)) since.set(k, Date.now());
  for (const k of [...since.keys()]) if (!keys.has(k)) since.delete(k);

  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  useEffect(() => {
    if (!armed) return;
    const timer = window.setTimeout(() => setArmed(false), 4000);
    return () => clearTimeout(timer);
  }, [armed]);

  const first = Math.min(...host.controllers.map((c) => since.get(keyOf(c)) ?? now));
  const kickAll = () => {
    if (!armed) return setArmed(true);
    setArmed(false);
    void api.host?.act("kickAll");
  };
  const n = host.controllers.length;

  return (
    <div className="controlled">
      <section className="controlled-banner" role="status">
        <IconShield size={180} className="controlled-mark" />
        <div className="controlled-head">
          <h1>
            {t("controlled.title")}
            <span className="controlled-time mono">{fmtDuration(now - first)}</span>
          </h1>
          <p>{t("controlled.count", { n })}</p>
        </div>
        <button className="controlled-kick" onClick={kickAll}>
          {armed ? t("host.confirmAgain") : t("host.kickAll")}
        </button>
      </section>

      <div className="controlled-list">
        <h2>{t("controlled.devices")}</h2>
        {host.controllers.map((c) => (
          <div className="card controlled-item" key={keyOf(c)}>
            <span className="controlled-icon">
              <IconMonitor size={24} />
            </span>
            <div className="controlled-info">
              <strong>{c.name || t("host.unknownDevice")}</strong>
              <span className="muted small">
                <span className="tag">{t("controlled.remoteControl")}</span>
                {t("controlled.duration", { time: fmtDuration(now - (since.get(keyOf(c)) ?? now)) })}
                <span> · {c.ip}</span>
                {c.safety && (
                  <span>
                    {" · "}
                    {t("host.safety")} <span className="mono">{c.safety}</span>
                  </span>
                )}
              </span>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
