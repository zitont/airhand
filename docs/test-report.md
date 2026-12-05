# 验收报告：Windows 局域网直连防火墙自动放行

- 验收日期：2026-12-05
- 验收目标：工作区未提交改动中的防火墙主题 8 文件（`client/src-tauri/src/firewall.rs`（新增）、`lib.rs`、`winsvc/ipc.rs`、`config.rs`；`client/src/locales/zh.ts`、`en.ts`、`components/Home.tsx`、`lib/api.ts`）。工作区其余在途改动（Android、link/proto 等）不在本次范围。
- 验收环境：本机 Windows 10.0.26200 x64；dev 构建 `client/src-tauri/target/debug/airhand.exe`（v0.4.1 控制台）；本机存在官方安装版 `D:\app\cx\Airhand\airhand.exe` 及其 SYSTEM 服务（与 dev exe 不同文件 → dev 走非服务模式，符合预期分支）。
- 判定：**接受（有条件）** —— 门禁全绿；dev 实测 added / exists / 改端口重建 / 文案收敛全部通过；declined 与 SYSTEM 静默两条路径本机环境无法触发实测（原因见下），以代码评审 + 策略证据佐证。

## 1. 门禁复跑（控制器亲自执行）

| 命令 | 目录 | 结果 | 证据原文 |
|---|---|---|---|
| `cargo check --all-targets` | client/src-tauri | 通过 | `Finished \`dev\` profile [unoptimized + debuginfo] target(s) in 0.55s`（退出码 0） |
| `cargo test --lib` | client/src-tauri | 通过，与实现方报数一致 | `test result: ok. 129 passed; 0 failed; 17 ignored; … finished in 9.79s` |
| `npm run test`（typecheck + node --test） | client | 通过，与实现方报数一致 | `ℹ tests 137 ℹ pass 137 ℹ fail 0` |
| `npm run build` | client | 通过 | `✓ built in 141ms`（退出码 0） |

按要求未对 src-tauri 跑 `cargo fmt`。

## 2. 基线探针

- `netsh advfirewall firewall show rule name=AirhandLAN` → `没有与指定标准相匹配的规则。`（退出码 1）：本机验收前无 `AirhandLAN` 规则，与实现方报告一致。
- 测前 airhand 进程：`50228`（Services 会话，官方服务）、`74220`（`D:\app\cx\Airhand\airhand.exe --background`，官方托盘）、`77592`（会话 9，提权/他账户，路径不可读，全程未动）。单实例互斥为 `Local\\Airhand.SingleInstance`（会话内），故测前经 PowerShell 正常退出 `74220`，测毕已以 `--background` 重启官方托盘（新 PID 54036）。

## 3. dev 构建实测（真实 UI 操作）

方式：`npm run tauri dev`（PID 15420），经 WebView2 CDP（`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9223`）对真实渲染的「设置→网络」页执行鼠标点击/输入，非旁路调用。

- 前置文案检查：打开设置页时「局域网直连」卡片仅有开关、端口、「修改后重新启动 Airhand 生效。」，**无常驻误导性防火墙提示文案**（旧文案「防火墙需要放行这个端口」在 zh/en locale 中已不存在）。
- **added**：开关从「已关闭」点为「已开启」（默认端口 48610）→ 界面显示「已自动添加防火墙放行规则（AirhandLAN，UDP）」；`netsh … verbose` 显示规则 `方向: 入 / 协议: UDP / 本地端口: 48610,48611 / 配置文件: 域,专用,公用 / 操作: 允许`。
- **端口不匹配 → 删旧重建**：改端口 48701、再 48702 并重新开启，规则 `本地端口` 每次只剩 `<新端口>,48611`；`grep -c "规则名称"` = 1（无残留重复规则）。原文见 `docs/test-evidence/netsh-rule-48702.txt`。
- **exists 短路**：端口 48702 不动，关闭再开启 → 界面显示「防火墙已放行这个端口（规则 AirhandLAN，UDP）」；开关前后 `powershell.exe` 进程数不变（1→1，且该 1 个是无关的 CodeArts 残留终端）→ 未新起提权进程（不弹 UAC、无闪删闪加）。
- **关闭开关不删规则**（设计决定，顺带核实）：置「已关闭」后界面不出现任何防火墙文案，规则仍在。

## 4. 未能实测项（如实标注）

- **declined（取消 UAC）— not-run**。原因：本机 UAC 策略为静默升权，取消路径无法触发。证据：`HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System` → `EnableLUA=1, ConsentPromptBehaviorAdmin=0, PromptOnSecureDesktop=0`；当前账户属 `BUILTIN\\Administrators`（过滤令牌，组属性「只用于拒绝」）。三轮操作期间 tasklist 始终无 `consent.exe`，规则均在 2–3 秒内加好，即 UAC 未弹出、自动放行。两次向用户约定「这轮点取消」均因无对话框可点而不成立。
  - 佐证（白盒）：`firewall::apply` 在 `add_via_uac` 返回 false 且 `rule_exists()` 为 false 时返回 `declined`；Home.tsx 仅 `fw === "declined"` 时渲染 `lan.fwDeclined`（含 `UDP {port}` 插值）；zh/en locale 均存在该键。
- **SYSTEM 服务静默链路（安装版 + 匹配服务）— not-run**。dev exe 与注册服务 `D:\app\cx\Airhand\airhand.exe` 不同文件 → `winsvc::installed_here()` 为 false，走不到 `ToAgent::SetLan` 分支。安装版验证步骤清单：
  1. 用安装程序「为所有用户安装」并确认 Airhand 服务运行；
  2. 打开托盘控制台 → 设置 → 网络 → 开启局域网直连；
  3. 预期：无 UAC 弹窗；数秒内界面显示「已自动添加防火墙放行规则」；`netsh advfirewall firewall show rule name=AirhandLAN verbose` 出现含 `localport=<port>,48611` 的规则；
  4. 服务日志（`info!(enabled, port, "LAN settings saved")`）确认 `SetLan` 已被处理；安装目录 `config.toml` 出现 `[lan]` 新值；
  5. 改端口重复 2–4，确认删旧重建；同端口重复保存应显示 exists 文案。
- 其他：`unsupported`（非 Windows）与 `skipped` 分支无法在本机触发，代码评审确认（`skipped` 已在 dev 实测中出现，见第 3 节）。

## 5. 发现的问题（仅现象，未改代码）

1. **（环境差异，非缺陷）** 本机 UAC 策略静默升权，「弹一次 UAC 兜底」在此机器上表现为「无感秒加」；验收 declined 文案需在 UAC 提示策略为「始终通知」的机器上补测。
2. **（范围外残留）** 工作区有实现方实验留下的未跟踪文件 `client/src-tauri/check-fw.tmp`（cargo check 日志），建议清理。
3. **（测试残留，已恢复）** dev 测试把本机规则从「无」建到 `48702,48611`，测毕已删除该规则回到基线（`netsh … show rule` → 无匹配）；dev 配置文件 `target/debug/config.toml` 留下 `[lan] enabled = false, port = 48702`（dev 专用目录，不影响官方版）。

## 6. 复现步骤（供安装版补测/复核）

1. 确认无其它 airhand 托盘实例（单实例互斥）；`client/` 下 `npm run tauri dev`；
2. 设置 → 网络 → 「局域网直连」点「已关闭」→ 观察 UAC/文案；
3. 改「监听端口」→ 关→开开关触发保存 → `netsh advfirewall firewall show rule name=AirhandLAN verbose` 核对 `本地端口`；
4. 同端口再关→开 → 应显示 exists 文案且无提权进程新建。

## 验收结论

**接受**。8 文件防火墙主题在门禁、基线、dev 实测（added / exists / 删旧重建 / 文案收敛 / 关闭不删规则）各条均通过；declined 与 SYSTEM 静默链路因本机条件不满足标 not-run，已给出白盒证据与安装版补测清单，不构成阻塞。

---

# 修复轮窄范围复测（2026-12-05 14:00–14:30）

复测对象：评审修复 M1/C1/C3/N1（`apply` 确认改用 `rule_matches`、字段核对、CP_OEMCP 解码、port 0/48611 拦截、declined 新文案、清理 check-fw.tmp）。dev 实例 PID 68624，经 WebView2 CDP 真实操作；期间与用户约定独占窗口。

## 7. 门禁复跑（控制器亲跑）

| 命令 | 结果原文 |
|---|---|
| `cargo check --all-targets` | exit 0 |
| `cargo test --lib` | `test result: ok. 131 passed; 0 failed; 17 ignored; … finished in 10.66s`（与自报一致，129→131 对应新增 2 个 firewall 测试） |
| `cargo test --lib firewall` | `test firewall::tests::has_port_pair_matches_only_whole_pairs … ok` / `matches_good_rules_in_both_languages … ok` / `matches_rejects_tampered_fields … ok`，`3 passed; 0 failed` |
| `npm run test` | `ℹ tests 137 ℹ pass 137 ℹ fail 0` |
| `npm run build` | `✓ built in 169ms`（exit 0） |

## 8. 残留与引用清理

- `git status --short | grep -iE "check-fw|probe"` → 无输出（check-fw.tmp 已删）；
- `grep -rn "rule_exists" client/src-tauri/src` → `no rule_exists refs`（旧函数已彻底移除）；
- 白盒核对 `firewall.rs::apply`：确认/复核均用 `rule_matches(port)`（L197、L205），`add_via_uac` 注释明确"退出码不代表 netsh 加成功"。

## 9. C3：保留端口 48611 拦截

- **前端拦截（真机）**：设置-网络页端口框真实输入 `48611`，鼠标点击卡片空白触发失焦保存 → 界面出现错误框：`端口 48611 留给局域网设备发现，换一个监听端口`；同时刻 `config.toml` 保持 `port = 48702` 未写、无防火墙变动、无新提权进程 → **未发保存，通过**。
- **后端直发（绕过前端，经 `window.__TAURI_INTERNALS__.invoke('set_lan_config', …)`）**：
  - `port: 48611` → reject `{"detail":"invalid LAN port","kind":"failed"}`；
  - `port: 0` → reject `{"detail":"invalid LAN port","kind":"failed"}`；
  - 两次均无副作用（配置文件、规则、进程不变）→ **通过**。

## 10. C1：篡改规则识破 + 删旧重建（本轮重点黑盒）

1. 正常态基线：开关开启（端口 48702），`verbose` 显示 `已启用: 是 / 方向: 入 / 协议: UDP / 本地端口: 48702,48611 / 操作: 允许`；
2. 提权破坏：`netsh advfirewall firewall set rule name=AirhandLAN new enable=no` → netsh 回显 `已更新 1 规则。确定。`，`show rule` 变为 `已启用: 否`（端口对仍完整——上轮旧算法在此会假绿报 exists）；
3. 界面同端口再保存（真实点击开关）→ 1 轮轮询即出现 `已自动添加防火墙放行规则（AirhandLAN，UDP）`（= 判不匹配走重建，返回 added）；`verbose` 恢复 `已启用: 是 / 入 / UDP / 48702,48611 / 允许` → **识破+重建通过**；
4. exists 短路反证：端口不动再失焦保存 → 界面 `防火墙已放行这个端口（规则 AirhandLAN，UDP）`；保存前后 `powershell.exe` 进程集合不变（同一 PID 43204，仅内存抖动）→ 无新提权进程、无闪删闪加 → **exists 判定非常真、短路仍生效，通过**。
5. 附带：本机控制台码页 936（GBK，`[Console]::OutputEncoding.CodePage` = 936），步骤 3/4 的字段匹配是从 GBK 输出的中文标签解出来的 → **CP_OEMCP 解码路径已在本机 936 码页下黑盒覆盖**（"Unicode UTF-8" 系统另属未测环境）。

## 11. declined 新文案（白盒，维持 not-run）

- `zh.ts:146`：`"lan.fwDeclined": "防火墙规则添加未成功（服务里自动添加失败，或弹的 UAC 授权被取消），别的设备可能连不上；需要手动放行 UDP {port}"`；
- `en.ts:139`：`"The firewall rule wasn't added (the service couldn't add it automatically, or the UAC prompt was declined) — allow UDP {port} manually …"`；
- `Home.tsx` 仅 `fw === "declined"` 渲染该条 → 兼容两种原因、含 `{port}` 插值，白盒**通过**；渲染路径实测受限于本机静默升权策略（§4），维持 not-run。

## 12. 过程观察（非缺陷裁决，未改码）

- netsh 的 `set rule … new enabled=` 参数名不存在（报 `'enabled' 不是这个指令的有效参数`），正确是 `enable=`——与本改动无关，仅记录。
- 设置卡片仅在挂载时读一次 `lan.get()`：测试期间观测到"他方改动 config.toml 后卡片显示滞后、重进页面后恢复正确"，属既有交互特性（本轮修复未涉及），供 UI 侧参考。
- 14:03 左右用户在回答接管确认前操作过 dev 窗口（改中继服务器为 `8.138.229.89:4433`、开过局域网）；此后用户同意独占操作，无再冲突。

## 13. 环境恢复与复测判定

- 测试规则已删：`netsh … show rule name=AirhandLAN` → `没有与指定标准相匹配的规则。`；dev `config.toml` 恢复 `[lan] enabled = false, port = 48702`；
- dev 实例（68624）已退出；篡改过程临时文件 `C:\project-tamper.log` 已提权删除；
- 官方托盘已按原参数恢复：`D:\app\cx\Airhand\airhand.exe --background`（新 PID 19052）；服务 50228、未知进程 77592 全程未动。

**复测判定：接受**。本轮 5 项：门禁（含 131/3 firewall/137/build）通过、残留清理通过、C3 前后端拦截通过、C1 篡改识破重建 + exists 反证通过（并覆盖 936 码页解码）、declined 新文案白盒通过（渲染实测维持 not-run）。无回归。

---

# declined（UAC 取消）补验轮（2026-12-05 15:00 前后）

本轮把 §4/§11 维持 not-run 的「declined 渲染路径」在本机补成黑盒实测：经用户授权临时把 UAC 策略改为「始终通知 + 安全桌面」，弹框由用户本人操作，测毕还原。dev 实例 `"target\debug\airhand.exe"`（PID 43348），CDP 真实点击；业务代码零改动、未 commit。

## 14. 前置与策略改复

- 步骤 1 留底（改前实测，注意与任务描述的 PromptOnSecureDesktop=1 不符，以实测为准）：
  `EnableLUA : 1 / ConsentPromptBehaviorAdmin : 0 / PromptOnSecureDesktop : 0`；`netsh … name=AirhandLAN` → `没有与指定标准相匹配的规则。`（无残留，开关不会走 exists 短路）。
- 步骤 2 提权改策略（趁静默升权一次完成）后读回：`EnableLUA : 1 / ConsentPromptBehaviorAdmin : 2 / PromptOnSecureDesktop : 1` ✅。

## 15. declined 实测

- **第 1 发（无效轮）**：端口置 48755、点开关 → `consent.exe`（PID 26956）出现 1 秒即消失——弹框被秒点「是」→ 规则建成 `48755,48611`、界面 `已自动添加防火墙放行规则…`。按卡点预案记无效轮、删规则后重试一次。
- 清理两次反复：第 1 次删除弹框被误点「取消」（PowerShell 原文 `Start-Process : … 无法运行此命令 …: 操作已被用户取消。`）；第 2 次删除成功 → `没有与指定标准相匹配的规则。`。
- **第 2 发（有效轮）**：先关开关（save(false)→skipped，无弹框），再开启 → `consent.exe` 出现→消失（用户点「取消」）→ 结果三件套：
  1. 界面 declined 新文案原文：`防火墙规则添加未成功（服务里自动添加失败，或弹的 UAC 授权被取消），别的设备可能连不上；需要手动放行 UDP 48755` —— **端口插值 48755 正确**；
  2. `netsh … show rule name=AirhandLAN` → `没有与指定标准相匹配的规则。` —— **无假绿、无残留半态**；
  3. `config.toml` → `enabled = true / port = 48755` —— 配置照常保存（设计行为，已记录）。
- 佐证：旧 declined 词条「没有添加防火墙规则…」已从界面匹配不到，新词条命中 → Home.tsx `fw === "declined"` 渲染路径 + locale 更新均实证生效。
- 附注：本轮第一次点开关时，失焦先把 `save(false, 48755)` 存了盘（skipped，不弹框），属既有交互时序，非缺陷。

## 16. 策略还原与终态

- 步骤 5 弹框（用户点「是」）→ 读回与步骤 1 留底逐项一致：`EnableLUA : 1 / ConsentPromptBehaviorAdmin : 0 / PromptOnSecureDesktop : 0` —— **未把用户留在"始终通知"**。
- 步骤 6 终态：开关已关（config `[lan] enabled = false, port = 48755`）；dev（43348）退出、CDP 9223 关闭；官方托盘按原参数恢复并核验命令行 `"D:\app\cx\Airhand\airhand.exe" --background`（新 PID 47876）；服务 50228、未知进程 77592 全程未动；`netsh` 确认规则仍无。

## 17. 补验判定

**接受**。declined 渲染路径由 not-run 转为黑盒实测通过（新文案、端口插值、无假绿、配置落盘四项全中）；UAC 策略已按留底还原；两轮弹框的用户误点均已如实记录。至此 §4 遗留 not-run 仅剩：SYSTEM 服务静默全链路、安装版验证清单（沿用，需装机环境）。

---

# 安装版 SYSTEM 静默链路补验（2026-12-05 14:20–14:47）

本机唯一遗留 not-run 项闭环：用当前工作树（含防火墙主题全部改动）打 release NSIS 包，就地升级覆盖 `D:\app\cx\Airhand`，在服务模式下验证 SetLan→SYSTEM netsh 全链路。未 commit、未改业务代码。

## 18. 打包与安装

- 注入复核：`scripts/build-local.ps1` 设 `AIRHAND_SERVER/AIRHAND_SERVER_FP/AIRHAND_UPDATE_REPO`（`option_env!` 编译期注入）；本次以同样变量后台跑 `npm run tauri build`：`Finished \`release\` profile … in 4m 14s` → `Running makensis … Finished 1 bundle at …Airhand_0.4.1_x64-setup.exe (4.50 MiB)`；产物 `14:29:34`，`grep -a` 在 release exe 内命中 `8.138.229.89:4433`、`b0e90510…586d0`、`zitont/airhand` 三串。
- 留底：安装目录 `config.toml` 备份至 `%LOCALAPPDATA%\Temp\airhand-install-config.bak.toml`，SHA256 `e504b24b…96366`；重点值 `server=8.138.229.89:4433 / server_fp=b0e90510… / code=898258`。
- 升级：CommandLine 确认官方托盘（47876）后停止；`Airhand_0.4.1_x64-setup.exe /S` 提权静默跑完（hooks：已装 AllUsers → 自动同方式就地升级）。装后核对：`BINARY_PATH_NAME : "D:\app\cx\Airhand\airhand.exe" --service` 未变、`STATE : 4 RUNNING`（服务重启，新 PID 8924）、`D:\app\cx\Airhand\airhand.exe` mtime `14:29:26`（新构建）、**`config.toml` SHA256 与留底逐字节一致** `e504b24b…96366`。
- 观察：安装器以**提权态**重启了托盘（PID 58976，命令行不可读）；旧未知进程 77592 被升级 `--stop` 清掉（此前身份未明，随本次升级消失，记录）。

## 19. 五项核心验证（安装版控制台，`http://tauri.localhost/`，CDP 9224 真实操作）

全程 consent.exe 1s 采样监控（`docs/test-evidence/consent-watch-install-round.log`）：14:33:22 起 **0 次命中**；每步即时 `tasklist | grep -c consent` 亦为 0。诚实说明：本机策略已还原为 0/0（静默升权），"consent 不出现"对本机任何提权都平凡成立——因此本链路的**真证据是下面三条反证**：①非提权 shell 对安装目录 `touch` → `Permission denied`（ACL 探针），而 `[lan]` 每次照常落盘 → 写盘者只能是服务里的 SYSTEM；②每次结果态规则 GUID 变化与否符合预期（exists 不重建 / 篡改与改端口重建）；③服务路径不产生任何 powershell 提权子进程。

| 项 | 操作 | 结果原文 | 判定 |
|---|---|---|---|
| a 开启 | 端口 48755，点开关 | 2 秒内 `已自动添加防火墙放行规则（AirhandLAN，UDP）`；verbose `已启用: 是 / 方向: 入 / 协议: UDP / 本地端口: 48755,48611 / 操作: 允许`；config `enabled = true` | ✅ |
| b exists | 同端口关→开 | 界面 `防火墙已放行这个端口（规则 AirhandLAN，UDP）`；`Get-NetFirewallRule` 显示单条规则持续存在，无闪删 | ✅ |
| c 篡改 | 提权 `set rule … new enable=no`（`已启用: 否`）→ 同端口重开 | 界面回 `已自动添加…`（服务 `rule_matches` 识破），verbose 四字段恢复；GUID `422C0079…`→`D94FD739…`（确实删旧重建） | ✅ |
| d 改端口 | 48999 失焦保存 | `本地端口: 48999,48611`（旧值 48755 不残留）、GUID 变新（`04B92139…`）、无弹框、界面 added | ✅ |
| e 48611 | 端口填 48611 失焦 | 错误框 `端口 48611 留给局域网设备发现，换一个监听端口`；config/规则零变化 | ✅ |

## 20. 回归面

- 控制台首屏 `在线`、`本机控制码 898 258`（与留底 `code = 898258` 一致）、设备列表 ELS-AN00/aliyun.local 保留 → 升级后中转连接正常（服务日志按设计不落盘：`只输出到 stderr，绝不写日志文件`，故以 UI 在线态+控制码为证）。

## 21. 收尾与本机终态

- 开关已关（`[lan] enabled = false, port = 48999`，最后端口值保留，属用户数据无害）；测试规则已删：`Get-NetFirewallRule -DisplayName AirhandLAN` → 找不到任何规则，`netsh` → `没有与指定标准相匹配的规则。`；
- 自研安装版留在本机（用户拍板）：服务 8924 RUNNING（`"D:\app\cx\Airhand\airhand.exe" --service`）+ 其会话 9 子进程 44652（与测前 77592 同角色，正常架构）+ 托盘 24780（CommandLine 核验 `"D:\app\cx\Airhand\airhand.exe" --background`）；测试期开过 CDP 的控制台实例已退出、9224 已关；
- 过程中的两次误判均已如实记录：一次关开关被输入框残留 48611 的前端拦截挡住（填回有效值后正常）；一次失焦抢跑把 enabled=true 又写回并重建规则（随后按流程再关）。

## 22. 本轮判定

**接受**。SYSTEM 服务静默全链路（a 静默加规则、b exists 短路、c 篡改识破重建、d 改端口删旧重建、e 保留端口拦截）在安装版上黑盒通过，config 逐字节保留、控制码/服务器回归无恙、consent 监控 0 命中；升级过程无半装残留。至此 `docs/test-report.md` 各节遗留 not-run 全部清零（UTF-8 码页系统的解码分支除外，属其它机器环境）。
