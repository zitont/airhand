// 首页（新建连接标签）：左边是导航，右边是选中的页面（选中哪一页记在 store.home，切到别的标签再回来时还在）。
//
// 导航：
// * 我的设备：最近连过的几台（点开是它的详情页，在那里连接、改名、移除），和"全部设备"；
// * 远程协助 → 开始协助：本设备的控制码、配对码（桌面版，见 ThisDevice），和输入控制码连接别的电脑（ConnectCard）；
// * 设置（最下面）：常规、网络（服务器）、更新（桌面版）、快捷键（桌面版）。标题栏的齿轮里也有同样的设置，会话中也能用。
import { Controlled } from "./Controlled";
import { useHost } from "./ThisDevice";
import { WINDOW_MODE } from "../lib/session-window";
import { useEffect, useState, type ReactNode } from "react";
import { api, toProblem, type LanConfig, type LanQr, type LaunchItem, type QualitySettings, type SavedDevice } from "../lib/api";
import { addLaunchItem, connectTo, forgetDevice, removeLaunchItem, renameDevice } from "../lib/actions";
import { bestCodec } from "../lib/codec";
import { MAX_LAUNCH, deviceTitle, fmtCode, launchTitle, relativeTime, validLaunch } from "../lib/devices";
import { getLang, useT } from "../lib/i18n";
import { problemText, sessionStateText } from "../lib/messages";
import type { RemoteSession } from "../lib/session";
import {
  DEFAULT_PRESET,
  PRESETS,
  matchPreset,
  presetDesc,
  presetName,
  presetSettings,
  type PresetId,
} from "../lib/presets";
import { store, useSession, useStore, type HomePage, type SettingsTab } from "../lib/store";
import { breakablePath, CopyButton, Keys, LangSwitch, ServerDetails, UpdateGroup } from "./AppMenu";
import { AllDevices, ConnectCard, PAIRING_PROBLEMS } from "./ConnectView";
import {
  IconArrowRight,
  IconAssist,
  IconBolt,
  IconChevron,
  IconClose,
  IconFile,
  IconFolder,
  IconGlobe,
  IconGrid,
  IconMonitor,
  IconPencil,
  IconPhone,
  IconPlus,
  IconPorts,
  IconSettings,
  IconTrash,
  IconWarn,
} from "./Icons";
import { ThisDevice } from "./ThisDevice";

/** 导航里"我的设备"下面最多列出这么多台（最近连过的），其余的在"全部设备"里 */
const NAV_DEVICES = 5;

export function Home() {
  const host = useHost();
  const page = useStore((s) => s.home);
  const devices = useStore((s) => s.devices);
  // 详情页上的那台被移除了（例如在别的地方）：回到全部设备
  const missing = page.kind === "device" && !devices.some((d) => d.code === page.code);
  useEffect(() => {
    if (missing) store.setHome({ kind: "all" });
  }, [missing]);

  // 桌面版主窗口：本机被控中时只显示这一页（见 Controlled.tsx）
  if (WINDOW_MODE === "home" && host && host.controllers.length > 0) return <Controlled host={host} />;

  return (
    <div className="home">
      <Nav page={page} />
      <div className="home-page" key={pageKey(page)}>
        <div className="page-wrap">
          {page.kind === "assist" && <AssistPage />}
          {page.kind === "all" && <AllDevicesPage removed={removedOnDetail} />}
          {page.kind === "device" && !missing && <DevicePage code={page.code} />}
          {page.kind === "settings" && <SettingsPage tab={page.tab} />}
        </div>
      </div>
    </div>
  );
}

const pageKey = (p: HomePage) => (p.kind === "device" ? `device-${p.code}` : p.kind);

/** 在详情页上移除的那台：到全部设备页还能撤销（只用一次） */
let removedOnDetail: SavedDevice | undefined;

// ───────────────────────── 导航 ─────────────────────────

function Nav({ page }: { page: HomePage }) {
  const t = useT();
  const devices = useStore((s) => s.devices);
  const sessions = useStore((s) => s.sessions);
  const windows = useStore((s) => s.openWindows);
  const [devicesOpen, setDevicesOpen] = useState(true);
  const [assistOpen, setAssistOpen] = useState(true);
  const go = (p: HomePage) => store.setHome(p);
  const open = new Set([...sessions.map((s) => s.code), ...windows]);
  // 正在看的那台不在最近几台里时也列出来，选中的一项总看得到
  let listed = devices.slice(0, NAV_DEVICES);
  if (page.kind === "device" && !listed.some((d) => d.code === page.code)) {
    const d = devices.find((d) => d.code === page.code);
    if (d) listed = [...listed, d];
  }

  return (
    <nav className="home-nav" aria-label={t("nav.label")}>
      <div className="nav-scroll">
        <NavGroup
          icon={<IconMonitor size={17} />}
          label={t("devices.title")}
          open={devicesOpen}
          onToggle={setDevicesOpen}
        >
          {listed.map((d) => (
            <NavItem
              key={d.code}
              active={page.kind === "device" && page.code === d.code}
              icon={<span className="nav-avatar">{deviceTitle(d).slice(0, 1).toUpperCase()}</span>}
              label={deviceTitle(d)}
              live={open.has(d.code)}
              title={`${deviceTitle(d)} · ${fmtCode(d.code)}`}
              onClick={() => go({ kind: "device", code: d.code })}
            />
          ))}
          <NavItem
            active={page.kind === "all"}
            icon={<IconGrid size={17} />}
            label={t("nav.allDevices")}
            count={devices.length || undefined}
            onClick={() => go({ kind: "all" })}
          />
        </NavGroup>
        <NavGroup icon={<IconAssist size={17} />} label={t("nav.assist")} open={assistOpen} onToggle={setAssistOpen}>
          <NavItem
            active={page.kind === "assist"}
            icon={<IconBolt size={17} />}
            label={t("nav.startAssist")}
            onClick={() => go({ kind: "assist" })}
          />
        </NavGroup>
      </div>
      <div className="nav-foot">
        <NavItem
          active={page.kind === "settings"}
          icon={<IconSettings size={17} />}
          label={t("menu.title")}
          dot={useStore((s) => !!(s.update?.enabled && s.update.state === "available"))}
          onClick={() => go({ kind: "settings", tab: page.kind === "settings" ? page.tab : "general" })}
        />
      </div>
    </nav>
  );
}

function NavGroup({
  icon,
  label,
  open,
  onToggle,
  children,
}: {
  icon: ReactNode;
  label: string;
  open: boolean;
  onToggle: (open: boolean) => void;
  children: ReactNode;
}) {
  return (
    <div className="nav-group">
      <button className="nav-group-head" aria-expanded={open} onClick={() => onToggle(!open)}>
        <span className="nav-icon">{icon}</span>
        <span className="nav-label">{label}</span>
        <IconChevron size={15} className={`nav-chevron ${open ? "open" : ""}`} />
      </button>
      {open && <div className="nav-items">{children}</div>}
    </div>
  );
}

function NavItem({
  active,
  icon,
  label,
  title,
  count,
  live,
  dot,
  onClick,
}: {
  active: boolean;
  icon: ReactNode;
  label: string;
  title?: string;
  count?: number;
  /** 有打开着的会话 */
  live?: boolean;
  /** 右上角的小点（设置：有新版本） */
  dot?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      className={`nav-item ${active ? "active" : ""}`}
      aria-current={active ? "page" : undefined}
      title={title ?? label}
      onClick={onClick}
    >
      <span className="nav-icon">
        {icon}
        {dot && <span className="title-dot" />}
      </span>
      <span className="nav-label">{label}</span>
      {live && <span className="dot live" />}
      {count !== undefined && <span className="nav-count">{count}</span>}
    </button>
  );
}

// ───────────────────────── 远程协助 ─────────────────────────

function AssistPage() {
  const t = useT();
  const server = useStore((s) => s.server);
  const serverProblem = useStore((s) => s.serverProblem);
  const online = server.state === "connected";
  return (
    <>
      <h1 className="page-title">{t("nav.assist")}</h1>
      {/* 连不上服务器：整页只说这一次（两张卡里各自的那条删掉了）。会自动重试，重试期间也留着 */}
      {!online && serverProblem && (
        <div className="error-box soft left" role="status">
          <span className={`dot ${server.state === "connecting" ? "connecting" : "closed"}`} />
          <span>
            {problemText(serverProblem)}
            <span className="muted small block">
              {t(server.state === "connecting" ? "server.retrying" : "server.retryLater")}
            </span>
          </span>
        </div>
      )}
      {api.host && <ThisDevice />}
      <ConnectCard />
    </>
  );
}

// ───────────────────────── 全部设备 ─────────────────────────

function AllDevicesPage({ removed }: { removed: SavedDevice | undefined }) {
  const t = useT();
  const count = useStore((s) => s.devices.length);
  // 只撤销一次：离开再回来就没有了
  const [first] = useState(() => {
    removedOnDetail = undefined;
    return removed;
  });
  return (
    <>
      <h1 className="page-title">
        {t("nav.allDevices")}
        {count > 0 && <span className="page-count">{count}</span>}
      </h1>
      <AllDevices removedFirst={first} />
    </>
  );
}

// ───────────────────────── 一台设备 ─────────────────────────

/**
 * 详情页的状态：正在控制 > 服务器没连上 > 未连接（工具栏也用这个）。
 * 客户端没有「对方在不在线」这种常驻信号——只有连上之后才知道（`onHostOnline` 只通知在等的那台），
 * 所以这里不写「在线 / 离线」，免得把服务器连上了说成对方在线
 */
function deviceState(session: RemoteSession | undefined, windowOpen: boolean, serverUp: boolean) {
  if (session?.state === "live" || windowOpen) return "live" as const;
  return serverUp ? ("idle" as const) : ("serverDown" as const);
}

/** 预览区：M1 只有占位图（缩略图是 M3） */
function DevicePreview({ title, os, state }: { title: string; os: string; state: "live" | "idle" | "serverDown" }) {
  const t = useT();
  const mobile = /android|ios|iphone|ipad/i.test(os);
  return (
    <div className={`device-preview ${state}`} role="img" aria-label={t("device.preview", { name: title })}>
      {mobile ? <IconPhone size={40} /> : <IconMonitor size={40} />}
      <span className="device-preview-name">{title}</span>
      <span className="device-badge">
        <span className={`dot ${state === "live" ? "live" : state === "serverDown" ? "closed" : ""}`} />
        {t(`device.${state}`)}
      </span>
    </div>
  );
}

function DevicePage({ code }: { code: string }) {
  const t = useT();
  const d = useStore((s) => s.devices.find((x) => x.code === code))!;
  const session = useStore((s) => s.sessions.find((x) => x.code === code));
  // 桌面版：这台在自己的窗口里连着
  const windowOpen = useStore((s) => s.openWindows.includes(code));
  const draft = useStore((s) => s.draft);
  const server = useStore((s) => s.server);
  const decoders = useStore((s) => s.decoders);
  useSession(session);
  const [renaming, setRenaming] = useState(false);
  // 画质：默认用上次的（没记下的用默认预设）；选了别的就按选的连
  const last = d.quality ? matchPreset(d.quality) : null;
  const [choice, setChoice] = useState<PresetId | null>(null);
  const fallback = draft?.preset ?? DEFAULT_PRESET;
  /** 选中的预设；null = 自定义（上次的画质不是哪个预设） */
  const selected = choice ?? (d.quality ? last : fallback);

  const title = deviceTitle(d);
  const online = server.state === "connected";
  const state = deviceState(session, windowOpen, online);
  // openSession 把连接中、连不上的原因放在新建连接标签的输入里（Draft）：是这台的才显示
  const mine = draft?.digits.join("") === code;
  const busy = !!draft?.busy && mine;
  const error = mine && !draft?.busy ? draft?.error : null;
  const codec = bestCodec(decoders);
  const settings = choice ? presetSettings(choice, codec) : (d.quality ?? presetSettings(fallback, codec));
  const connect = () => {
    if (!busy && (online || session || windowOpen)) void connectTo(code, settings);
  };
  const remove = () => {
    forgetDevice(code);
    removedOnDetail = d;
    store.setHome({ kind: "all" });
  };

  const status = session
    ? session.state === "live"
      ? t("devices.open")
      : sessionStateText(session)
    : windowOpen
      ? t("devices.open")
      : t(state === "serverDown" ? "device.serverDown" : "device.idle");

  return (
    <>
      <div className="page-head">
        {/* 没连上时不显示：状态在预览区的徽标上，「上次连接」在下面的信息区 */}
        {(session || windowOpen) && (
          <span className={`pill ${session && session.state !== "live" ? "connecting" : "live"}`}>{status}</span>
        )}
        {renaming ? (
          <input
            className="device-rename page-rename"
            autoFocus
            defaultValue={title}
            maxLength={60}
            aria-label={t("devices.rename")}
            onFocus={(e) => e.target.select()}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                renameDevice(code, e.currentTarget.value);
                setRenaming(false);
              } else if (e.key === "Escape") setRenaming(false);
            }}
            onBlur={(e) => {
              renameDevice(code, e.currentTarget.value);
              setRenaming(false);
            }}
          />
        ) : (
          <h1 className="page-title inline" title={title}>
            {title}
          </h1>
        )}
        <span className="page-tools">
          <button className="icon-btn subtle" title={t("devices.rename")} onClick={() => setRenaming(true)}>
            <IconPencil size={15} />
          </button>
          <button className="icon-btn subtle" title={t("devices.forget")} onClick={remove}>
            <IconTrash size={15} />
          </button>
        </span>
      </div>

      <section className="card device-card">
        <DevicePreview title={title} os={d.os} state={state} />
        <dl className="device-facts">
          <div>
            <dt>{t("connect.code")}</dt>
            <dd className="mono">{fmtCode(d.code)}</dd>
            <dd>
              <CopyButton text={d.code} />
            </dd>
          </div>
          {d.os && (
            <div>
              <dt>{t("device.os")}</dt>
              <dd>{d.os}</dd>
            </div>
          )}
          {d.name && d.name !== title && (
            <div>
              <dt>{t("device.name")}</dt>
              <dd>{d.name}</dd>
            </div>
          )}
          <div>
            <dt>{t("device.usedAt")}</dt>
            <dd>{relativeTime(d.lastUsed, Date.now(), getLang() === "zh" ? "zh-CN" : "en") || "–"}</dd>
          </div>
        </dl>
        <div className="device-bar">
          <div className="device-quality">
            <span className="host-label">{t("connect.quality")}</span>
            <div className="segmented presets">
              {last === null && d.quality && (
                <button className={selected === null ? "active" : ""} onClick={() => setChoice(null)}>
                  {t("connect.customQuality")}
                </button>
              )}
              {PRESETS.map((p) => {
                const active = selected === p.id;
                return (
                  <button
                    key={p.id}
                    className={active ? "active" : ""}
                    title={presetDesc(p.id)}
                    onClick={() => setChoice(p.id)}
                  >
                    {presetName(p.id)}
                  </button>
                );
              })}
            </div>
          </div>
          <button
            className="primary-btn device-connect"
            disabled={busy || (!online && !session && !windowOpen)}
            onClick={connect}
          >
            {busy ? <span className="spinner" /> : <IconBolt size={18} />}
            <span>
              {busy
                ? t("connect.busy")
                : session
                  ? t("device.switchTo")
                  : windowOpen
                    ? t("device.switchToWindow")
                    : !online
                      ? t("connect.waitServer")
                      : t("connect.go")}
            </span>
          </button>
        </div>
        <QuickLaunch d={d} />
        {error && (
          <div className="error-box" role="alert">
            <IconWarn size={15} />
            <span>
              {problemText(error)}
              {PAIRING_PROBLEMS.has(error.kind) && (
                <button className="text-btn block-btn" onClick={() => store.setHome({ kind: "assist" })}>
                  {t("device.enterPairing")}
                </button>
              )}
            </span>
          </div>
        )}
        <DeviceToolbar code={code} session={session} windowOpen={windowOpen} settings={settings} />
      </section>
    </>
  );
}

// ───────────────────────── 连接后的工具栏 ─────────────────────────

/** 连接后的快捷入口：M1 只有「切到那边去」，跨窗口的动作留给 M3 */
function DeviceToolbar({
  code,
  session,
  windowOpen,
  settings,
}: {
  code: string;
  session?: RemoteSession;
  windowOpen: boolean;
  settings: QualitySettings;
}) {
  const t = useT();
  const multi = useStore((s) => s.sessions.length >= 2);
  if (!session && !windowOpen) return null;
  if (WINDOW_MODE === "home") {
    return (
      <div className="device-toolbar">
        <button className="outline-btn" onClick={() => void connectTo(code, settings)}>
          <IconArrowRight size={16} />
          <span>{t("device.toolbar.window")}</span>
        </button>
      </div>
    );
  }
  return (
    <div className="device-toolbar">
      <button className="outline-btn" onClick={() => session && store.setView(session.id)}>
        <IconArrowRight size={16} />
        <span>{t("device.toolbar.enter")}</span>
      </button>
      {multi && (
        <button className="outline-btn" onClick={() => store.setView("grid")}>
          <IconGrid size={16} />
          <span>{t("device.toolbar.grid")}</span>
        </button>
      )}
    </div>
  );
}

// ───────────────────────── 快速启动 ─────────────────────────

const launchIcon = (kind: LaunchItem["kind"]) =>
  kind === "url" ? <IconGlobe size={18} /> : kind === "folder" ? <IconFolder size={18} /> : <IconFile size={18} />;

/** 快速启动：几格「打开」的目标 + 末尾的添加格。M1 只存不发：点格子只是收起添加表单，发命令是 M2 */
function QuickLaunch({ d }: { d: SavedDevice }) {
  const t = useT();
  const [adding, setAdding] = useState(false);
  const items = d.launch ?? [];
  const full = items.length >= MAX_LAUNCH;
  return (
    <div className="device-launch">
      <div className="launch-head">
        <strong>{t("device.quickLaunch")}</strong>
        <span className="muted small">{t("device.quickLaunchHint")}</span>
      </div>
      {items.length === 0 && !adding ? (
        <button className="launch-empty" onClick={() => setAdding(true)}>
          <IconPlus size={16} />
          <span>{t("device.quickLaunchEmpty")}</span>
        </button>
      ) : (
        <div className="launch-grid">
          {items.map((x) => (
            <div className="launch-item" key={`${x.kind}-${x.value}`}>
              <button
                className="launch-main"
                title={x.value}
                onClick={() => setAdding(false)}
                onKeyDown={(e) => {
                  if (e.key === "Delete") removeLaunchItem(d.code, x.value);
                }}
              >
                <span className="launch-icon">{launchIcon(x.kind)}</span>
                <span className="launch-name">{x.title || launchTitle(x.kind, x.value)}</span>
              </button>
              <button
                className="launch-del"
                title={t("device.remove")}
                aria-label={t("device.remove")}
                onClick={() => removeLaunchItem(d.code, x.value)}
              >
                <IconClose size={12} />
              </button>
            </div>
          ))}
          {adding ? (
            <AddLaunch code={d.code} os={d.os} onDone={() => setAdding(false)} />
          ) : (
            <button className="launch-item add" disabled={full} onClick={() => setAdding(true)}>
              <IconPlus size={18} />
              <span>{t("device.add")}</span>
            </button>
          )}
        </div>
      )}
    </div>
  );
}

/** 添加一格：就地展开在「添加」格的位置 */
function AddLaunch({ code, os, onDone }: { code: string; os: string; onDone: () => void }) {
  const t = useT();
  const [kind, setKind] = useState<LaunchItem["kind"]>("url");
  const [value, setValue] = useState("");
  const bad = value.trim() !== "" && !validLaunch(kind, value);
  const submit = () => {
    if (!validLaunch(kind, value)) return;
    addLaunchItem(code, { kind, value: value.trim(), title: "" });
    setValue("");
    onDone();
  };
  return (
    <div className="launch-item open">
      <div className="segmented">
        {(["url", "folder", "app"] as const).map((k) => (
          <button key={k} className={kind === k ? "active" : ""} onClick={() => setKind(k)}>
            {t(`device.add.${k}`)}
          </button>
        ))}
      </div>
      <input
        autoFocus
        className="launch-input"
        value={value}
        placeholder={kind === "url" ? "https://…" : /windows/i.test(os) ? "C:\\…" : "/…"}
        aria-label={t(`device.add.${kind}`)}
        onChange={(e) => setValue(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") submit();
          else if (e.key === "Escape") onDone();
        }}
      />
      {bad && <span className="launch-err">{t(kind === "url" ? "device.invalidUrl" : "device.invalidPath")}</span>}
      <div className="launch-actions">
        <button className="text-btn" onClick={onDone}>
          {t("confirm.cancel")}
        </button>
        <button className="primary-btn small" disabled={bad || !value.trim()} onClick={submit}>
          {t("device.add")}
        </button>
      </div>
    </div>
  );
}

// ───────────────────────── 设置 ─────────────────────────

function SettingsPage({ tab }: { tab: SettingsTab }) {
  const t = useT();
  const app = useStore((s) => s.app);
  const updates = useStore((s) => !!s.update?.enabled && !!api.updates);
  const web = api.kind === "web";
  const tabs: SettingsTab[] = [
    "general",
    "network",
    ...(updates ? ["update" as const] : []),
    ...(web ? [] : ["keys" as const]),
  ];
  const current = tabs.includes(tab) ? tab : "general";

  return (
    <>
      <h1 className="page-title">{t("menu.title")}</h1>
      <div className="tabs" role="tablist">
        {tabs.map((id) => (
          <button
            key={id}
            role="tab"
            aria-selected={current === id}
            className={current === id ? "active" : ""}
            onClick={() => store.setHome({ kind: "settings", tab: id })}
          >
            {t(`settings.tab.${id}` as const)}
          </button>
        ))}
      </div>

      {current === "general" && (
        <div className="set-list">
          <SetRow
            icon={<IconMonitor size={20} />}
            title={t("menu.name")}
            hint={web ? t("menu.nameHintWeb") : undefined}
            control={<span className="set-value">{app?.hostname || t("common.thisComputer")}</span>}
          />
          <SetRow icon={<IconGlobe size={20} />} title={t("menu.language")} control={<LangSwitch />} />
          {app?.configPath && (
            <SetRow
              icon={<IconFile size={20} />}
              title={t("menu.config")}
              hint={
                <>
                  {t("menu.configHint")}
                  <span className="set-path mono">{breakablePath(app.configPath)}</span>
                </>
              }
              control={<CopyButton text={app.configPath} />}
            />
          )}
          <p className="page-hint muted small">
            {t(web ? "menu.versionWeb" : "menu.version", { version: app?.version ?? "—" })}
          </p>
        </div>
      )}

      {current === "network" && (
        <>
          <section className="card set-card server-card">
            <ServerDetails />
          </section>
          <LanSettingsCard />
        </>
      )}

      {current === "update" && (
        <section className="card set-card">
          <UpdateGroup />
        </section>
      )}

      {current === "keys" && (
        <section className="card set-card">
          <p className="muted small">{t("menu.shortcutsHint")}</p>
          <div className="am-keys">
            <Keys keys={["Ctrl", "T"]}>{t("shortcut.newTab")}</Keys>
            <Keys keys={["Ctrl", "W"]}>{t("shortcut.closeTab")}</Keys>
            <Keys keys={["Ctrl", "Tab"]}>{t("shortcut.nextTab")}</Keys>
            <Keys keys={["Ctrl", "1~9"]}>{t("shortcut.nthTab")}</Keys>
            <Keys keys={["Ctrl", "Shift", "T"]}>{t("shortcut.reopen")}</Keys>
          </div>
        </section>
      )}
    </>
  );
}

/** 设置的一行：左边图标、标题和说明，右边控件 */
function SetRow({
  icon,
  title,
  hint,
  control,
}: {
  icon: ReactNode;
  title: string;
  hint?: ReactNode;
  control: ReactNode;
}) {
  return (
    <div className="set-row">
      <span className="set-icon">{icon}</span>
      <span className="set-text">
        <span className="set-title">{title}</span>
        {hint && <span className="set-hint">{hint}</span>}
      </span>
      <span className="set-control">{control}</span>
    </div>
  );
}

/** 局域网发现广播占用的 UDP 端口（和 Rust 的 airhand_proto::lan::BEACON_PORT 一致）：不能用作监听端口 */
const LAN_BEACON_PORT = 48611;

/** 局域网直连（被控端）：开关和监听端口。改了之后重新启动 Airhand 生效 */
function LanSettingsCard() {
  const t = useT();
  const lan = api.lanSettings;
  const [cfg, setCfg] = useState<LanConfig | null>(null);
  const [port, setPort] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [fw, setFw] = useState<string | null>(null);
  const [qr, setQr] = useState<LanQr | null>(null);

  useEffect(() => {
    if (!lan) return;
    void lan
      .get()
      .then((c) => {
        setCfg(c);
        setPort(String(c.port));
      })
      .catch((e) => setError(problemText(toProblem(e))));
  }, [lan]);

  // 打开时显示二维码（地址 + 当前配对码）；改了开关之后重新取
  useEffect(() => {
    const get = api.lanQr;
    if (!get) return;
    if (!cfg?.enabled) {
      setQr(null);
      return;
    }
    let alive = true;
    void get()
      .then((v) => {
        if (alive) setQr(v);
      })
      .catch(() => {
        if (alive) setQr(null);
      });
    return () => {
      alive = false;
    };
  }, [cfg?.enabled]);

  if (!lan) return null;

  const save = async (enabled: boolean) => {
    if (busy || !cfg) return;
    setBusy(true);
    try {
      const next = Math.min(65535, Math.max(1, Math.trunc(Number(port) || cfg.port)));
      // 后端同样会拒绝（set_lan_config）；这里先拦，给用户看得懂的提示而不是通用报错
      if (next === LAN_BEACON_PORT) {
        setError(t("lan.portReserved", { port: String(next) }));
        return;
      }
      const r = await lan.set(enabled, next);
      setCfg(r.config);
      setPort(String(r.config.port));
      setFw(r.firewall);
      setError(null);
    } catch (e) {
      // Tauri 命令失败时 reject 的是 Problem 对象：直接 String() 会变成 "[object Object]"
      setError(problemText(toProblem(e)));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="card set-card">
      <div className="set-list">
        <SetRow
          icon={<IconGlobe size={20} />}
          title={t("lan.title")}
          hint={t("lan.hint")}
          control={
            <button className="primary-btn" disabled={!cfg || busy} onClick={() => cfg && void save(!cfg.enabled)}>
              {cfg?.enabled ? t("lan.on") : t("lan.off")}
            </button>
          }
        />
        <SetRow
          icon={<IconPorts size={20} />}
          title={t("lan.port")}
          hint={t("lan.portHint")}
          control={
            <input
              className="line-input"
              type="number"
              min={1}
              max={65535}
              value={port}
              disabled={!cfg || busy}
              onChange={(e) => setPort(e.target.value)}
              onBlur={() => cfg && void save(cfg.enabled)}
            />
          }
/>
        {cfg?.enabled && (
          <div className="lan-qr">
            {qr ? (
              <>
                {/* 后端用 qrcode 生成的 SVG（内容是本机地址 + 配对码） */}
                <div className="lan-qr-code" dangerouslySetInnerHTML={{ __html: qr.svg }} />
                <div className="lan-qr-info">
                  <span className="mono">{qr.addr}</span>
                  <span className="muted small">{t("lan.qrHint", { pairing: qr.pairing })}</span>
                </div>
              </>
            ) : (
              <p className="muted small">{t("lan.qrUnavailable")}</p>
            )}
          </div>
        )}
        {error && (
          <div className="error-box left" role="alert">
            <IconWarn size={15} />
            <span>{error}</span>
          </div>
        )}
        <p className="muted small">{t("lan.restart")}</p>
        {/* 规则加好了（added/exists）只报好消息；要用户手动放行只在 declined 时说 */}
        {fw === "added" && <p className="muted small">{t("lan.fwAdded")}</p>}
        {fw === "exists" && <p className="muted small">{t("lan.fwExists")}</p>}
        {fw === "declined" && (
          <p className="muted small">{t("lan.fwDeclined", { port: String(cfg?.port ?? "") })}</p>
        )}
      </div>
    </section>
  );
}
