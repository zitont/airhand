//! 局域网直连的 Windows 防火墙规则（`AirhandLAN`，放行 UDP 入站）。
//!
//! * 查询（规则是否真的按当前端口放行了）不需要提权，托盘进程随时可做；
//! * 添加 / 重建需要管理员权限，两条路：
//!   - 服务里的被控端（SYSTEM）直接运行 netsh，静默完成、不弹 UAC（[`add_silent`]）；
//!   - 托盘的兜底（仅为当前用户安装、调试构建）：弹一次 UAC 提权跑 netsh，用户可以取消（[`add_via_uac`]）。
//!
//! 开启或改端口时都先删旧规则再按当前端口加（[`apply`]），保证端口和设置一致。
//! 加没加成功一律用 [`rule_matches`] 核对（不核对 netsh 的退出码：UAC 路径外层 `Start-Process`
//! 不透传内层退出码，先删后加时旧规则也可能让"存在"假绿）。

use std::os::windows::process::CommandExt;
use std::time::{Duration, Instant};

/// 防火墙规则名
pub const RULE: &str = "AirhandLAN";

/// CREATE_NO_WINDOW：netsh / powershell 都不要在托盘或服务进程里闪黑框
const NO_WINDOW: u32 = 0x0800_0000;

fn netsh(args: &[String]) -> std::io::Result<std::process::Output> {
    std::process::Command::new("netsh")
        .args(args)
        .creation_flags(NO_WINDOW)
        .output()
}

/// 规则之外还要核对的字段（"字段名 → 可接受的值"，小写比较）。值核对必须连着字段名：
/// `否` / `No` 在正常规则里也会出现（边缘遍历），只扫值会误判。
/// 本机 netsh 输出实测（zh）：`方向: 入`、`操作: 允许`、`已启用: 是`、`协议: UDP`；
/// 英文为 `Direction: In`、`Action: Allow`、`Enabled: Yes`、`Protocol: UDP`。
/// 其它系统语言认不出字段名 → [`fields_ok`] 判不匹配 → 删旧重建：宁可静默多加一次规则，
/// 不误报"已放行"（UAC 兜底路径多弹一次，方向同样安全）
const CHECK_FIELDS: &[(&[&str], &[&str])] = &[
    (&["protocol", "协议"], &["udp"]),
    // "入站/Inbound" 是保险写法，实测值是单字"入/In"
    (&["direction", "方向"], &["in", "inbound", "入", "入站"]),
    (&["action", "操作"], &["allow", "允许"]),
    (&["enabled", "已启用"], &["yes", "是"]),
];

/// netsh 输出里"这条规则真的放行了"的全部字段都匹配（协议 UDP、方向入站、操作允许、已启用是）
fn fields_ok(text: &str) -> bool {
    CHECK_FIELDS.iter().all(|(labels, values)| {
        text.lines().any(|line| {
            let Some((k, v)) = line.split_once([':', '：']) else {
                return false;
            };
            // 值两边有对齐用的空白（含全角空格），trim 都算空白
            let (k, v) = (k.trim().to_lowercase(), v.trim().to_lowercase());
            labels.iter().any(|l| *l == k) && values.iter().any(|w| *w == v)
        })
    })
}

/// 文本里是否独立出现了"端口,广播端口"这一对（我们总是按这个顺序成对写入 localport，先归一化", "的排版差异）。
/// 按"数字和逗号"切段：`148610,48611` 不算命中，规则 ID（GUID，不含逗号）也不会假命中
fn has_port_pair(text: &str, port: u16) -> bool {
    let needle = format!("{port},{}", airhand_proto::lan::BEACON_PORT);
    text.replace(", ", ",")
        .split(|c: char| !(c.is_ascii_digit() || c == ','))
        .any(|tok| tok == needle)
}

/// 纯文本判定（[`rule_matches`] 的可单测部分）：端口对 + 四个字段。任一读不到或矛盾都为 false
fn matches_text(text: &str, port: u16) -> bool {
    has_port_pair(text, port) && fields_ok(text)
}

/// netsh 重定向输出的解码：开了"使用 Unicode UTF-8"的系统直接就是 UTF-8，否则跟随系统 OEM 码页
/// （中文 Windows 是 GBK/936）。两种都要能核对字段名，否则中文安装版上永远判不匹配
fn decode_console(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_owned();
    }
    use windows::Win32::Globalization::{
        CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar,
    };
    // 先问长度（缓冲区传 None）再转换；任何一步失败都退回 lossy（退回后就认不出中文标签，走删旧重建）
    let len = unsafe {
        MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS::default(), bytes, None)
    };
    if len <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let mut wide = vec![0u16; len as usize];
    let n = unsafe {
        MultiByteToWideChar(
            CP_OEMCP,
            MULTI_BYTE_TO_WIDE_CHAR_FLAGS::default(),
            bytes,
            Some(&mut wide),
        )
    };
    if n <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    String::from_utf16_lossy(&wide[..n as usize])
}

/// 现有规则是不是真的按 `port` 放行了：端口对 + 协议 / 方向 / 操作 / 启用四个字段都对（verbose 输出，
/// 查询不需要提权）。查不到、读不准、语言不认识都算不匹配：宁可删旧重建，不误报"已放行"
/// （用户把这条规则改成 TCP、出站、阻止或停用时，端口对还在——必须识破）
pub fn rule_matches(port: u16) -> bool {
    let out = match netsh(&[
        "advfirewall".into(),
        "firewall".into(),
        "show".into(),
        "rule".into(),
        format!("name={RULE}"),
        "verbose".into(),
    ]) {
        Ok(o) if o.status.success() => o,
        _ => return false,
    };
    matches_text(&decode_console(&out.stdout), port)
}

/// 等规则匹配 `port`（服务处理需要一点时间）。时限内出现返回 true
pub fn wait_for_match(port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if rule_matches(port) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// 删掉这条规则（不存在时 netsh 报错，忽略）
fn delete_rule() {
    let _ = netsh(&[
        "advfirewall".into(),
        "firewall".into(),
        "delete".into(),
        "rule".into(),
        format!("name={RULE}"),
    ]);
}

/// 加规则：放行 `port` 和广播端口的 UDP 入站（当前进程要有管理员 / SYSTEM 权限才加得上）
fn add_rule(port: u16) -> bool {
    netsh(&[
        "advfirewall".into(),
        "firewall".into(),
        "add".into(),
        "rule".into(),
        format!("name={RULE}"),
        "dir=in".into(),
        "action=allow".into(),
        "protocol=UDP".into(),
        format!("localport={port},{}", airhand_proto::lan::BEACON_PORT),
        "profile=any".into(),
    ])
    .map(|o| o.status.success())
    .unwrap_or(false)
}

/// 静默添加（重建）：服务里的被控端以 SYSTEM 运行，直接跑 netsh 就够，不弹 UAC
pub fn add_silent(port: u16) -> bool {
    delete_rule();
    add_rule(port)
}

/// 用 UAC 提权添加（重建）：托盘的兜底（仅为当前用户安装、调试构建）。
/// 用户在授权框里取消时返回 false；加没加成功由调用方用 [`rule_matches`] 确认
pub fn add_via_uac(port: u16) -> bool {
    // 先删旧规则再加（改过端口时旧的就不对了）；删掉不存在的规则 netsh 会报错，重定向丢掉
    let inner = format!(
        "netsh advfirewall firewall delete rule name={RULE} >$null; \
         netsh advfirewall firewall add rule name={RULE} dir=in action=allow \
         protocol=UDP localport={port},{beacon} profile=any",
        beacon = airhand_proto::lan::BEACON_PORT,
    );
    let outer = format!(
        "Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-Command','{inner}'"
    );
    // CREATE_NO_WINDOW：外层的 powershell 只负责弹 UAC，别闪黑框。
    // 注意：这个退出码只说明"提权流程跑完了"，不代表 netsh 加成功了（Start-Process 不透传内层退出码）
    std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &outer])
        .creation_flags(NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// 确保规则按 `port` 真的放行：已匹配就不动（`exists`）；否则删旧重建，
/// 并用 [`rule_matches`] 复核（不能只查"规则存在"：UAC 路径不透传内层退出码，
/// add 失败或旧规则没删干净时"存在"是假绿，端口还是旧值）。
/// `via_uac`：弹 UAC 提权（托盘兜底）；false：当前进程直接跑 netsh（SYSTEM 服务）
/// 返回 `exists` / `added` / `declined`
pub fn apply(port: u16, via_uac: bool) -> &'static str {
    if rule_matches(port) {
        return "exists";
    }
    let ok = if via_uac {
        add_via_uac(port)
    } else {
        add_silent(port)
    };
    if ok && rule_matches(port) {
        "added"
    } else {
        "declined"
    }
}

#[cfg(test)]
mod tests {
    use airhand_proto::lan::BEACON_PORT;

    /// 一份"没问题"的 zh 输出（字段名和取值按本机 netsh 实测格式，含对齐的全角空格）
    fn zh_ok(port: u16) -> String {
        format!(
            "\r\n规则名称:                             AirhandLAN\r\n\
             ----------------------------------------------------------------------\r\n\
             已启用:                               是\r\n\
             方向:                                 入\r\n\
             配置文件:                             域,专用,公用\r\n\
             分组:                                 \r\n\
             本地 IP:                              任何\r\n\
             远程 IP:                              任何\r\n\
             协议:                                 UDP\r\n\
             本地端口:     　                      {port},{beacon}\r\n\
             远程端口: 　     　                   任何\r\n\
             边缘遍历:                             否\r\n\
             操作:                                 允许\r\n",
            beacon = BEACON_PORT,
        )
    }

    fn en_ok(port: u16) -> String {
        format!(
            "Rule Name:                            AirhandLAN\n\
             Enabled:                              Yes\n\
             Direction:                            In\n\
             Profiles:                             Domain,Private,Public\n\
             Local IP:                             Any\n\
             Remote IP:                            Any\n\
             Protocol:                             UDP\n\
             Local Port:                           {port},{beacon}\n\
             Edge Traversal:                       Disabled\n\
             Action:                               Allow\n",
            beacon = BEACON_PORT,
        )
    }

    #[test]
    fn matches_good_rules_in_both_languages() {
        assert!(super::matches_text(&zh_ok(48610), 48610));
        assert!(super::matches_text(&en_ok(48610), 48610));
        // "边缘遍历: 否 / Edge Traversal: Disabled" 这些干扰值不影响判定
        // 端口对换了（旧规则残留）就判不匹配
        assert!(!super::matches_text(&zh_ok(48610), 50000));
        assert!(!super::matches_text(&en_ok(48610), 50000));
    }

    /// 用户把规则改坏（端口对还留着）→ 一律判不匹配，走删旧重建
    #[test]
    fn matches_rejects_tampered_fields() {
        let tampered = [
            ("协议改TCP", zh_ok(48610).replace("协议:                                 UDP", "协议:                                 TCP")),
            ("方向改出", zh_ok(48610).replace("方向:                                 入", "方向:                                 出")),
            ("操作改阻止", zh_ok(48610).replace("操作:                                 允许", "操作:                                 阻止")),
            ("已启用否", zh_ok(48610).replace("已启用:                               是", "已启用:                               否")),
            ("协议改TCP(en)", en_ok(48610).replace("Protocol:                             UDP", "Protocol:                             TCP")),
            ("方向改Out(en)", en_ok(48610).replace("Direction:                            In", "Direction:                            Out")),
            ("操作改Block(en)", en_ok(48610).replace("Action:                               Allow", "Action:                               Block")),
            ("已启用No(en)", en_ok(48610).replace("Enabled:                              Yes", "Enabled:                              No")),
            // 字段整体缺失（未知语言的 netsh 输出）：读不准就重建
            ("未知语言", "Name: AirhandLAN\nStatus: Aktiviert\nRichtung: Eingehend\n".to_string()),
            // 端口行整体没了（查询输出残缺）
            ("缺端口行", zh_ok(48610).replace(&format!("{},{}", 48610, BEACON_PORT), "任何")),
        ];
        for (what, text) in tampered {
            assert!(!super::matches_text(&text, 48610), "{what} 应判不匹配: {text}");
        }
    }

    #[test]
    fn has_port_pair_matches_only_whole_pairs() {
        let text = format!(
            "规则名: AirhandLAN2\n本地端口 入: 48610,{BEACON_PORT}\n远程端口: Any\n规则 ID: 148610-{BEACON_PORT}-abc\n更新时间: 2026/12/5"
        );
        assert!(super::has_port_pair(&text, 48610));
        // 单独出现、嵌在更长的数字串里（148610）、日期切片都不算
        assert!(!super::has_port_pair(&text, 4861));
        assert!(!super::has_port_pair(&format!("48611,{BEACON_PORT}"), 48610));
        assert!(!super::has_port_pair(&format!("localport={BEACON_PORT}"), BEACON_PORT));
        assert!(super::has_port_pair(
            &format!("localport={BEACON_PORT},{BEACON_PORT}"),
            BEACON_PORT
        ));
        // 逗号后带空格的排版也认
        assert!(super::has_port_pair(
            &format!("本地端口 入: 48610, {BEACON_PORT}"),
            48610
        ));
    }
}
