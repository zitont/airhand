// 首页（新建连接标签，见 Home.tsx）上的两块：
// * ConnectCard："远程协助"页上的"远控伙伴设备"：输入对方的控制码（要时还有配对码）、选画质，连接别的电脑；
// * AllDevices："全部设备"页：我的设备（连接过的电脑，保存在 config.toml 里），点一下打开它的详情页。
//
// 输入的内容放在 store 里（Draft），切到别的标签再回来时还在。
import { useEffect, useRef, useState } from "react";
import { api, type LanDevice, type SavedDevice } from "../lib/api";
import { connectLan, connectTo, fmtCode, forgetDevice, renameDevice, resetDraft, restoreDevice } from "../lib/actions";
import { WINDOW_MODE } from "../lib/session-window";
import { deviceTitle, matchDevice, relativeTime } from "../lib/devices";
import { getLang, useT } from "../lib/i18n";
import { problemText, sessionStateText } from "../lib/messages";
import { bestCodec } from "../lib/codec";
import {
  CODEC_LABEL,
  PRESETS,
  matchPreset,
  presetDesc,
  presetName,
  presetSettings,
  type PresetId,
} from "../lib/presets";
import type { RemoteSession } from "../lib/session";
import { store, useSession, useStore, type Draft } from "../lib/store";

/** 这些问题要用户输入配对码（对方的身份变了也是：重新配对才认新的身份） */
export const PAIRING_PROBLEMS = new Set(["pairingRequired", "pairingFailed", "pairingUnavailable", "hostKeyChanged"]);
import { IconBolt, IconClose, IconPencil, IconSearch, IconWarn } from "./Icons";

export function ConnectCard() {
  const t = useT();
  const draft = useStore((s) => s.draft);
  const server = useStore((s) => s.server);
  const decoders = useStore((s) => s.decoders);
  const devices = useStore((s) => s.devices);
  const home = useStore((s) => s.home);
  const codeInput = useRef<HTMLInputElement>(null);

  // 新建连接标签总是有的时候才显示这一页；万一没有（例如状态不一致），补一个
  useEffect(() => {
    if (!draft) store.newTab();
  }, [draft]);

  const [found, setFound] = useState<LanDevice[]>([]);
  // 局域网自动发现：每 2 秒刷新一次（网页版没有 lanDevices，不显示）
  useEffect(() => {
    const list = api.lanDevices;
    if (!list) return;
    let alive = true;
    const refresh = () => {
      void list()
        .then((devices) => {
          if (alive) setFound(devices);
        })
        .catch(() => {});
    };
    refresh();
    const timer = window.setInterval(refresh, 2000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, []);

  const busy = draft?.busy ?? false;
  const error = draft?.error ?? null;

  // 打开这一页时光标放在控制码里；连接失败后也是（要配对码时留在配对码里）
  // preventScroll：页面比窗口高时不要为了把输入框滚进视口而把标题顶出去
  useEffect(() => {
    codeInput.current?.focus({ preventScroll: true });
  }, [home]);
  useEffect(() => {
    if (!busy && error && !PAIRING_PROBLEMS.has(error.kind)) codeInput.current?.focus({ preventScroll: true });
  }, [busy, error]);

  if (!draft) return null;
  const { digits, preset, pairing, lanAddr } = draft;
  // 还不知道对方支持什么：先按本机能解码的选，连上后会按双方都支持的重新选（见 RemoteSession.fitCodec）
  const codec = bestCodec(decoders);
  const code = digits.join("");
  const lan = lanAddr.trim();
  const ready = lan.length > 0 || (/^\d{6}$/.test(code) && code[0] !== "0");
  const online = server.state === "connected";
  const canConnect = ready && !busy && (lan.length > 0 || online);
  // 输入的是我的设备里的：告诉用户是哪台
  const known = !lan && ready ? devices.find((d) => d.code === code) : undefined;

  // 对方要配对码（或者已经粘贴 / 输入了配对码）：显示配对码一栏
  const pairingProblem = error && PAIRING_PROBLEMS.has(error.kind);
  const showPairing = pairingProblem || pairing.length > 0;
  const pairingReady = /^\d{6}$/.test(pairing);

  const setCode = (text: string) => {
    const only = text.replace(/\D/g, "");
    const next = Array.from({ length: 6 }, (_, i) => only[i] ?? "");
    const patch: Partial<Draft> = { digits: next, error: null };
    // 一次粘贴了控制码和配对码（12 位）：后面 6 位是配对码
    if (only.length === 12) patch.pairing = only.slice(6);
    store.patchDraft(patch);
  };

  const connect = () => {
    if (!canConnect) return;
    if (lan) {
      void connectLan(lan, presetSettings(preset, codec), pairingReady ? pairing : null).then((ok) => {
        if (ok && WINDOW_MODE === "home") resetDraft();
      });
      return;
    }
    void connectTo(code, presetSettings(preset, codec), pairingReady ? pairing : null).then((ok) => {
      // 开了远程画面的窗口：这里清空，下次输别的
      if (ok && WINDOW_MODE === "home") resetDraft();
    });
  };

  return (
    <section className="card connect-card">
      <div className="card-head">
        <div>
          <h2>{t("assist.partner")}</h2>
          <p className="muted small">{t("connect.hint")}</p>
        </div>
      </div>
      <div className="card-body">
        <div className="connect-row">
          <label className="connect-field code">
            <span className="field-label">
              {t("connect.code")}
              {known && <span className="nt-known">{t("devices.known", { name: deviceTitle(known) })}</span>}
            </span>
            <input
              ref={codeInput}
              className={`line-input code-input ${error && !pairingProblem ? "invalid" : ""}`}
              value={code.length > 3 ? `${code.slice(0, 3)} ${code.slice(3)}` : code}
              inputMode="numeric"
              autoComplete="off"
              maxLength={7}
              placeholder={t("connect.codePlaceholder")}
              disabled={busy}
              onChange={(e) => setCode(e.target.value)}
              onPaste={(e) => (e.preventDefault(), setCode(e.clipboardData.getData("text")))}
              onKeyDown={(e) => e.key === "Enter" && connect()}
            />
          </label>
          <label className="connect-field lan">
            <span className="field-label">{t("connect.lanAddr")}</span>
            <input
              className="line-input"
              value={lanAddr}
              autoComplete="off"
              placeholder={t("connect.lanAddrPlaceholder")}
              disabled={busy}
              title={t("connect.lanHint")}
              onChange={(e) => store.patchDraft({ lanAddr: e.target.value })}
              onKeyDown={(e) => e.key === "Enter" && connect()}
            />
          </label>
          {showPairing && (
            <label className="connect-field pairing">
              <span className="field-label">{t("connect.pairing")}</span>
              <input
                className={`line-input code-input ${pairingProblem && !pairingReady ? "invalid" : ""}`}
                value={pairing}
                inputMode="numeric"
                autoComplete="off"
                maxLength={6}
                placeholder="000000"
                disabled={busy}
                title={t("connect.pairingHint")}
                autoFocus={!!pairingProblem}
                onChange={(e) => store.patchDraft({ pairing: e.target.value.replace(/\D/g, "").slice(0, 6) })}
                onKeyDown={(e) => e.key === "Enter" && connect()}
              />
            </label>
          )}
          <label className="connect-field quality">
            <span className="field-label">{t("connect.quality")}</span>
            <select
              className="line-input"
              value={preset}
              disabled={busy}
              title={`${presetDesc(preset)} · ${t("connect.prefer", { codec: CODEC_LABEL[codec] })}`}
              onChange={(e) => store.patchDraft({ preset: e.target.value as PresetId })}
            >
              {PRESETS.map((p) => (
                <option key={p.id} value={p.id}>
                  {presetName(p.id)}
                </option>
              ))}
            </select>
          </label>
          <button className="primary-btn connect-go" disabled={!canConnect} onClick={connect}>
            {busy ? <span className="spinner" /> : <IconBolt size={16} />}
            <span>{busy ? t("connect.busy") : !lan && !online ? t("connect.waitServer") : t("connect.go")}</span>
          </button>
        </div>

        {lan && <p className="muted small connect-note">{t("connect.lanHint")}</p>}
        {found.length > 0 && (
          <div className="connect-found">
            <p className="muted small">{t("connect.found")}</p>
            <div className="connect-found-list">
              {found.map((d) => (
                <button
                  key={d.key}
                  className="found-device"
                  disabled={busy}
                  onClick={() => store.patchDraft({ lanAddr: d.addr })}
                >
                  <span>{d.name || d.addr}</span>
                  <span className="muted small">
                    {d.os} · {d.addr}
                  </span>
                </button>
              ))}
            </div>
          </div>
        )}
        {pairingProblem && <p className="muted small connect-note">{t("connect.pairingHint")}</p>}
        {error && (
          <div className="error-box left" role="alert">
            <IconWarn size={15} />
            <span>{problemText(error)}</span>
          </div>
        )}
      </div>
    </section>
  );
}

/** 超过这么多台时显示搜索框 */
const SEARCH_FROM = 7;

/** 全部设备：连接过的电脑，最近连过的在前面。点一下打开详情页；可以重命名、移除（能撤销） */
export function AllDevices({ removedFirst }: { removedFirst?: SavedDevice }) {
  const t = useT();
  const devices = useStore((s) => s.devices);
  const saved = useStore((s) => s.devicesSaved);
  const sessions = useStore((s) => s.sessions);
  const [query, setQuery] = useState("");
  const [editing, setEditing] = useState<string | null>(null);
  // 在详情页上移除的：到这里来还能撤销
  const [removed, setRemoved] = useState<SavedDevice | null>(removedFirst ?? null);
  const onOpen = (d: SavedDevice) => store.setHome({ kind: "device", code: d.code });

  // 撤销的机会只保留一会儿
  useEffect(() => {
    if (!removed) return;
    const timer = window.setTimeout(() => setRemoved(null), 6000);
    return () => clearTimeout(timer);
  }, [removed]);

  const open = new Map(sessions.map((s) => [s.code, s]));
  const shown = devices.filter((d) => matchDevice(d, query));

  return (
    <section className="nt-devices">
      {devices.length >= SEARCH_FROM && (
        <label className="nt-search">
          <IconSearch size={14} />
          <input
            value={query}
            placeholder={t("devices.search")}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setQuery("")}
          />
        </label>
      )}

      {removed && (
        <div className="undo-bar" role="status">
          <span>{t("devices.removed", { name: deviceTitle(removed) })}</span>
          <button
            className="text-btn"
            onClick={() => {
              restoreDevice(removed);
              setRemoved(null);
            }}
          >
            {t("devices.undo")}
          </button>
        </div>
      )}

      <div className="device-list">
        {shown.map((d) => (
          <DeviceItem
            key={d.code}
            d={d}
            session={open.get(d.code)}
            disabled={false}
            editing={editing === d.code}
            onOpen={() => onOpen(d)}
            onEdit={(on) => setEditing(on ? d.code : null)}
            onForget={() => {
              forgetDevice(d.code);
              setRemoved(d);
            }}
          />
        ))}
      </div>
      {devices.length === 0 && !removed ? (
        // 第一次用：告诉用户连过的电脑会出现在这里
        <p className="nt-empty muted small">{t(saved ? "devices.empty" : "devices.hintWeb")}</p>
      ) : (
        shown.length === 0 && <p className="nt-empty muted small">{t("devices.noMatch")}</p>
      )}
      {devices.length > 0 && <p className="page-hint muted small">{t(saved ? "devices.hint" : "devices.hintWeb")}</p>}
    </section>
  );
}

function DeviceItem({
  d,
  session,
  disabled,
  editing,
  onOpen,
  onEdit,
  onForget,
}: {
  d: SavedDevice;
  /** 已经打开的标签（点一下就切过去） */
  session: RemoteSession | undefined;
  disabled: boolean;
  editing: boolean;
  onOpen: () => void;
  onEdit: (on: boolean) => void;
  onForget: () => void;
}) {
  const t = useT();
  useSession(session);
  const title = deviceTitle(d);
  // 打开着的可以随时切过去；其余的要等服务器连上、没有正在进行的连接
  const off = disabled && !session;
  const status = session
    ? session.state === "live"
      ? t("devices.open")
      : sessionStateText(session)
    : relativeTime(d.lastUsed, Date.now(), getLang() === "zh" ? "zh-CN" : "en");
  const p = d.quality ? matchPreset(d.quality) : null;
  const finish = (value: string | null) => {
    if (value !== null) renameDevice(d.code, value);
    onEdit(false);
  };

  return (
    <div
      role="button"
      tabIndex={0}
      className={`device-item ${session ? "open" : ""} ${off ? "disabled" : ""} ${editing ? "editing" : ""}`}
      title={[title !== d.name && d.name, d.os, fmtCode(d.code)].filter(Boolean).join(" · ")}
      onClick={() => !off && !editing && onOpen()}
      onKeyDown={(e) => e.key === "Enter" && !off && !editing && onOpen()}
    >
      <span className="avatar">{title.slice(0, 1).toUpperCase()}</span>
      <span className="device-meta">
        {editing ? (
          <input
            className="device-rename"
            autoFocus
            defaultValue={title}
            maxLength={60}
            onClick={(e) => e.stopPropagation()}
            onFocus={(e) => e.target.select()}
            onKeyDown={(e) => {
              e.stopPropagation();
              if (e.key === "Enter") finish(e.currentTarget.value);
              else if (e.key === "Escape") finish(null);
            }}
            onBlur={(e) => finish(e.currentTarget.value)}
          />
        ) : (
          <span className="device-name">{title}</span>
        )}
        <span className="device-sub">
          {session && <span className={`dot ${session.state}`} />}
          {fmtCode(d.code)}
          {status && ` · ${status}`}
          {!session && d.quality && ` · ${p ? presetName(p) : t("connect.customQuality")}`}
        </span>
      </span>
      {!editing && (
        <span className="device-actions">
          <button
            className="icon-btn subtle"
            title={t("devices.rename")}
            onClick={(e) => {
              e.stopPropagation();
              onEdit(true);
            }}
          >
            <IconPencil size={13} />
          </button>
          <button
            className="icon-btn subtle"
            title={t("devices.forget")}
            onClick={(e) => {
              e.stopPropagation();
              onForget();
            }}
          >
            <IconClose size={13} />
          </button>
        </span>
      )}
    </div>
  );
}
