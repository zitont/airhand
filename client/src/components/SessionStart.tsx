// 远程画面窗口里连上之前的那一页（桌面版，见 lib/session-window.ts）：正在连接；连不上时说明原因，
// 要配对码时在这里输入；可以重试或者关掉窗口。连上之后这个窗口就是那台电脑的画面（SessionView）。
import { useEffect, useRef } from "react";
import { api } from "../lib/api";
import { fmtCode, openSession } from "../lib/actions";
import { deviceTitle } from "../lib/devices";
import { useT } from "../lib/i18n";
import { problemText } from "../lib/messages";
import type { SessionBoot } from "../lib/session-window";
import { store, useStore } from "../lib/store";
import { PAIRING_PROBLEMS } from "./ConnectView";
import { IconBolt, IconMonitor, IconWarn } from "./Icons";

export function SessionStart({ boot }: { boot: SessionBoot }) {
  const t = useT();
  const draft = useStore((s) => s.draft);
  const server = useStore((s) => s.server);
  const device = useStore((s) => s.devices.find((d) => d.code === boot.code));
  const pairingInput = useRef<HTMLInputElement>(null);

  const busy = draft?.busy ?? true;
  const error = draft?.error ?? null;
  const pairing = draft?.pairing ?? "";
  const needsPairing = !!error && PAIRING_PROBLEMS.has(error.kind);
  const pairingReady = /^\d{6}$/.test(pairing);
  const online = server.state === "connected";

  useEffect(() => {
    if (needsPairing) pairingInput.current?.focus();
  }, [needsPairing]);

  const retry = () => {
    if (busy || !online || (needsPairing && !pairingReady)) return;
    void openSession(boot.code, boot.settings, { pairing: pairingReady ? pairing : null });
  };

  return (
    <div className="session-start">
      <section className="card start-card">
        <div className="start-head">
          <span className="start-icon">
            <IconMonitor size={26} />
          </span>
          <div>
            <h1>{device ? deviceTitle(device) : fmtCode(boot.code)}</h1>
            <p className="muted small mono">{fmtCode(boot.code)}</p>
          </div>
        </div>

        {busy || !draft ? (
          <div className="start-state" role="status">
            <span className="spinner" />
            <span>{online ? t("connect.busy") : t("connect.waitServer")}</span>
          </div>
        ) : (
          error && (
            <div className="error-box left" role="alert">
              <IconWarn size={15} />
              <span>{problemText(error)}</span>
            </div>
          )
        )}

        {needsPairing && !busy && (
          <div className="nt-field">
            <div className="nt-label">
              <span>{t("connect.pairing")}</span>
            </div>
            <input
              ref={pairingInput}
              className={`pairing-input ${pairingReady ? "" : "invalid"}`}
              value={pairing}
              inputMode="numeric"
              autoComplete="off"
              maxLength={7}
              placeholder="000 000"
              aria-label={t("connect.pairing")}
              onChange={(e) => store.patchDraft({ pairing: e.target.value.replace(/\D/g, "").slice(0, 6) })}
              onKeyDown={(e) => e.key === "Enter" && retry()}
            />
            <div className="preset-desc muted small">{t("connect.pairingHint")}</div>
          </div>
        )}

        {!busy && (
          <div className="start-actions">
            <button className="primary-btn" disabled={!online || (needsPairing && !pairingReady)} onClick={retry}>
              <IconBolt size={18} />
              <span>{t(needsPairing ? "connect.go" : "session.reconnect")}</span>
            </button>
            <button className="outline-btn" onClick={() => void api.frame?.close()}>
              {t("window.closeWindow")}
            </button>
          </div>
        )}
      </section>
    </div>
  );
}
