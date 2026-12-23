//! Почему устройства не видят друг друга: проверки сети для понятных ошибок связи по Wi-Fi.
//!
//! - Подключение не удалось — проверяем ещё раз и пингуем адрес: устройство не отвечает в сети вовсе
//!   (роутер не пускает устройства друг к другу, гостевая сеть, VPN) или отвечает, но к приложению
//!   не пускает (VPN, брандмауэр), или там приложение не ждёт связи.
//! - VPN на этом устройстве: туннель `tun…` на Android, адаптер с узнаваемым именем на Windows.
//! - Брандмауэр Windows: пускает ли он входящие подключения к приложению в нынешней сети, и одной
//!   кнопкой (с подтверждением администратора) — разрешить их из домашней сети.

use kit_core::AppNames;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

/// Повторная проверка подключения, когда первое не удалось.
const PROBE_WAIT: Duration = Duration::from_secs(2);

/// Зачем подключались: связь по коду или обмен со связанным устройством (`peer` — его имя).
#[derive(Clone, Copy)]
pub(crate) enum Purpose<'a> {
    Pair,
    Sync { peer: &'a str },
}

/// Что вышло при повторной проверке.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Probe {
    /// Подключение есть: прежняя ошибка — не про сеть.
    Fine,
    /// Отказ: устройство в сети, но приложение там подключений не ждёт.
    Refused,
    /// Ответа нет; `ping` — ответило ли устройство на пинг (`None` — пинг не удалось проверить).
    Silent { ping: Option<bool> },
    /// Адрес не в сети этого устройства.
    OtherNetwork,
}

/// Подключиться ещё раз и, если ответа нет, пингануть. Минуту не займёт: до двух секунд на подключение
/// и около двух — на пинг.
pub(crate) fn probe(addr: SocketAddr) -> Probe {
    let e = match TcpStream::connect_timeout(&addr, PROBE_WAIT) {
        Ok(_) => return Probe::Fine,
        Err(e) => e,
    };
    match e.kind() {
        ErrorKind::ConnectionRefused => Probe::Refused,
        ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable | ErrorKind::AddrNotAvailable if !in_my_network(addr.ip()) => Probe::OtherNetwork,
        _ => Probe::Silent { ping: ping(addr.ip()) },
    }
}

/// Почему не подключиться к `addr` и что делать — предложениями. `None` — подключение есть,
/// объяснять нечего. `vpn` — VPN на этом устройстве (имя адаптера).
pub(crate) fn explain(names: &AppNames, addr: SocketAddr, purpose: Purpose<'_>, probe: Probe, vpn: Option<&str>) -> Option<String> {
    let ip = addr.ip();
    let who = match purpose {
        Purpose::Pair => format!("Устройство {ip}"),
        Purpose::Sync { peer } => format!("«{peer}» ({ip})"),
    };
    let fix = "Подключите оба устройства к основной сети Wi-Fi и выключите VPN — или включите на телефоне точку доступа и подключите к ней компьютер.";
    let mut text = match probe {
        Probe::Fine => return None,
        Probe::Refused => match purpose {
            Purpose::Pair => format!("{who} в сети, но «{}» там связи не ждёт: откройте на том устройстве «Обмен по Wi-Fi» и нажмите «Показать код».", names.name),
            Purpose::Sync { .. } => format!("{who} в сети, но «{}» там не {}: откройте {} на том устройстве.", names.name, names.g("запущен", "запущена"), names.g("его", "её")),
        },
        Probe::Silent { ping: Some(true) } => format!(
            "{who} отвечает в сети, но «{}» на нём не принимает подключение. На том устройстве выключите VPN, а если это компьютер с Windows — разрешите «{}» в брандмауэре кнопкой «Разрешить» в разделе «Обмен по Wi-Fi».",
            names.name, names.name_acc
        ),
        Probe::Silent { ping } => format!(
            "{who} {}. Так бывает, когда роутер не пускает устройства друг к другу (гостевая сеть Wi-Fi или включена изоляция клиентов) или на одном из них включён VPN. {fix}",
            if ping == Some(false) { "не отвечает в сети, даже на пинг" } else { "не отвечает" }
        ),
        Probe::OtherNetwork => format!("{who} — в другой сети: до него отсюда не достучаться. {fix}"),
    };
    if let Some(v) = vpn {
        text.push_str(&format!(" На этом устройстве включён VPN («{v}»): выключите его на время обмена или разрешите в нём локальную сеть."));
    }
    Some(text)
}

/// Адрес из сети одного из подключений этого устройства.
pub(crate) fn in_my_network(ip: IpAddr) -> bool {
    let IpAddr::V4(ip) = ip else { return false };
    if_addrs::get_if_addrs().unwrap_or_default().iter().any(|i| match &i.addr {
        if_addrs::IfAddr::V4(v4) => same_subnet(ip, v4.ip, v4.netmask),
        _ => false,
    })
}

fn same_subnet(a: Ipv4Addr, b: Ipv4Addr, mask: Ipv4Addr) -> bool {
    let m = u32::from(mask);
    m != 0 && u32::from(a) & m == u32::from(b) & m
}

// ——— Пинг ———

/// Ответило ли устройство на пинг. `None` — пинг не запустить (или система не дала).
pub(crate) fn ping(ip: IpAddr) -> Option<bool> {
    let ip = ip.to_string();
    #[cfg(windows)]
    let out = {
        use std::os::windows::process::CommandExt;
        // Без окна консоли.
        std::process::Command::new("ping").args(["-n", "2", "-w", "1000", &ip]).creation_flags(CREATE_NO_WINDOW).output()
    };
    #[cfg(target_os = "android")]
    let out = std::process::Command::new("/system/bin/ping").args(["-c", "2", "-W", "1", &ip]).output();
    #[cfg(all(unix, not(target_os = "android")))]
    let out = std::process::Command::new("ping").args(["-c", "2", "-W", "1", &ip]).output();
    let out = out.ok()?;
    ping_answered(&format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

/// Разбор вывода `ping` на любом языке системы: в строке ответа всегда есть «TTL=»
/// (по-русски — «Ответ от …: число байт=32 время=3мс TTL=64»).
pub(crate) fn ping_answered(output: &str) -> Option<bool> {
    let o = output.to_ascii_lowercase();
    if o.contains("ttl=") {
        return Some(true);
    }
    if o.trim().is_empty() || o.contains("permission") || o.contains("not permitted") {
        return None;
    }
    Some(false)
}

// ——— VPN ———

/// VPN на этом устройстве — имя первого туннеля или адаптера VPN с адресом.
pub(crate) fn vpn() -> Option<String> {
    if_addrs::get_if_addrs().unwrap_or_default().into_iter().filter(|i| !i.is_loopback()).map(|i| i.name).find(|n| is_vpn_name(n))
}

/// Туннели VPN на Android и Linux (`tun0`, `ppp0`, `ipsec0`, `wg0`) и адаптеры клиентов VPN на Windows
/// (там у адаптера имя, а не номер: «AmneziaVPN», «WireGuard Tunnel», «OpenVPN Wintun»).
pub(crate) fn is_vpn_name(name: &str) -> bool {
    let n = name.to_lowercase();
    let tunnel = ["tun", "ppp", "ipsec", "wg"].iter().any(|p| n.strip_prefix(p).is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())));
    tunnel || ["vpn", "wireguard", "amnezia", "openvpn", "wintun", "tap-windows"].iter().any(|w| n.contains(w))
}

// ——— Брандмауэр Windows ———

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Имя правила брандмауэра, которое разрешает приложению входящие подключения из домашней сети.
pub(crate) fn firewall_rule(names: &AppNames) -> String {
    format!("{} — обмен по Wi-Fi", names.name)
}

#[cfg(any(windows, test))]
/// Строка в одинарных кавычках PowerShell.
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

#[cfg(any(windows, test))]
/// Скрипт: пускает ли брандмауэр входящие подключения к программе `exe` в нынешних сетях.
/// Печатает `allow` (брандмауэр выключен или есть разрешающее правило и нет запрещающего) или `block`.
pub(crate) fn firewall_check_script(exe: &str) -> String {
    format!(
        r#"$ErrorActionPreference = 'SilentlyContinue'
$p = {exe}
$cats = @(Get-NetConnectionProfile | ForEach-Object {{ $c = [string]$_.NetworkCategory; if ($c -eq 'DomainAuthenticated') {{ 'Domain' }} else {{ $c }} }})
$on = @(Get-NetFirewallProfile | Where-Object {{ [string]$_.Enabled -eq 'True' -and $cats -contains [string]$_.Name }})
if ($cats.Count -gt 0 -and $on.Count -eq 0) {{ 'allow'; exit }}
$rules = @(Get-NetFirewallApplicationFilter -Program $p | Get-NetFirewallRule | Where-Object {{ [string]$_.Direction -eq 'Inbound' -and [string]$_.Enabled -eq 'True' }})
function Covers($r) {{ $pr = [string]$r.Profile; if ($pr -eq 'Any') {{ return $true }}; foreach ($c in $cats) {{ if ($pr -match $c) {{ return $true }} }}; return $false }}
$block = @($rules | Where-Object {{ [string]$_.Action -eq 'Block' -and (Covers $_) }}).Count
$allow = @($rules | Where-Object {{ [string]$_.Action -eq 'Allow' -and (Covers $_) }}).Count
if ($block -eq 0 -and $allow -gt 0) {{ 'allow' }} else {{ 'block' }}"#,
        exe = ps_quote(exe)
    )
}

#[cfg(any(windows, test))]
/// Скрипт (от имени администратора): убрать прежние правила входящих для программы — среди них
/// и запрет, который Windows ставит, если её вопрос закрыли «Отмена», — и разрешить входящие
/// подключения из своей подсети во всех сетях.
pub(crate) fn firewall_allow_script(exe: &str, rule: &str) -> String {
    format!(
        r#"$p = {exe}
Get-NetFirewallApplicationFilter -Program $p -ErrorAction SilentlyContinue | Get-NetFirewallRule -ErrorAction SilentlyContinue | Where-Object {{ [string]$_.Direction -eq 'Inbound' }} | Remove-NetFirewallRule -ErrorAction SilentlyContinue
Get-NetFirewallRule -DisplayName {rule} -ErrorAction SilentlyContinue | Remove-NetFirewallRule -ErrorAction SilentlyContinue
New-NetFirewallRule -DisplayName {rule} -Direction Inbound -Action Allow -Program $p -Profile Any -RemoteAddress LocalSubnet | Out-Null"#,
        exe = ps_quote(exe),
        rule = ps_quote(rule)
    )
}

#[cfg(any(windows, test))]
/// Скрипт для `powershell -EncodedCommand`: UTF-16LE в base64 — без забот о кавычках и кириллице.
pub(crate) fn ps_encoded(script: &str) -> String {
    use base64::Engine;
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Пускает ли брандмауэр Windows входящие подключения к этому приложению (`None` — не узнать
/// или не Windows). Около секунды: PowerShell.
pub(crate) fn firewall_allows() -> Option<bool> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let exe = std::env::current_exe().ok()?;
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &ps_encoded(&firewall_check_script(&exe.to_string_lossy()))])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        match String::from_utf8_lossy(&out.stdout).trim() {
            "allow" => Some(true),
            "block" => Some(false),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    None
}

/// Разрешить входящие подключения из домашней сети: Windows спросит подтверждение администратора.
pub(crate) fn firewall_allow(rule: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let inner = ps_encoded(&firewall_allow_script(&exe.to_string_lossy(), rule));
        // Обычный PowerShell запускает PowerShell от имени администратора и ждёт его.
        let outer = format!("Start-Process -FilePath powershell.exe -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile','-NonInteractive','-EncodedCommand','{inner}'");
        let status = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &outer])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("PowerShell не запустить: {e}"))?;
        if !status.success() {
            return Err("Windows не дала прав администратора — правило брандмауэра не добавлено".into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = rule;
        Err("Брандмауэр настраивается только на Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: AppNames = AppNames { id: "polka", name: "Полка", name_acc: "Полку", name_gen: "Полки", feminine: true };

    fn addr() -> SocketAddr {
        "192.168.0.236:47510".parse().unwrap()
    }

    #[test]
    fn ping_output_in_any_language() {
        let ru = "Обмен пакетами с 192.168.0.236 по с 32 байтами данных:\nОтвет от 192.168.0.236: число байт=32 время=5мс TTL=64\n";
        let ru_lost = "Обмен пакетами с 192.168.0.236 по с 32 байтами данных:\nПревышен интервал ожидания для запроса.\nПакетов: отправлено = 2, получено = 0, потеряно = 2\n(100% потерь)";
        let ru_unreachable = "Ответ от 192.168.0.242: Заданный узел недоступен.\nПакетов: отправлено = 2, получено = 2, потеряно = 0\n(0% потерь)";
        let linux = "64 bytes from 192.168.0.242: icmp_seq=1 ttl=128 time=3.1 ms\n";
        let linux_lost = "2 packets transmitted, 0 received, 100% packet loss, time 1001ms\n";
        assert_eq!(ping_answered(ru), Some(true));
        assert_eq!(ping_answered(ru_lost), Some(false));
        assert_eq!(ping_answered(ru_unreachable), Some(false), "«узел недоступен» отвечает сам компьютер, а не устройство");
        assert_eq!(ping_answered(linux), Some(true));
        assert_eq!(ping_answered(linux_lost), Some(false));
        assert_eq!(ping_answered(""), None);
        assert_eq!(ping_answered("ping: socket: Operation not permitted"), None);
    }

    #[test]
    fn vpn_names() {
        for n in ["tun0", "tun1", "ppp0", "ipsec0", "wg0", "AmneziaVPN", "ProtonVPN", "WireGuard Tunnel", "OpenVPN Wintun", "TAP-Windows Adapter V9"] {
            assert!(is_vpn_name(n), "{n}");
        }
        for n in ["wlan0", "eth0", "rmnet_data0", "Беспроводная сеть", "Ethernet", "Wi-Fi", "tunnel", "vEthernet (Default Switch)", "lo"] {
            assert!(!is_vpn_name(n), "{n}");
        }
    }

    #[test]
    fn subnets() {
        let m = Ipv4Addr::new(255, 255, 255, 0);
        assert!(same_subnet(Ipv4Addr::new(192, 168, 0, 236), Ipv4Addr::new(192, 168, 0, 242), m));
        assert!(!same_subnet(Ipv4Addr::new(192, 168, 1, 5), Ipv4Addr::new(192, 168, 0, 242), m));
        assert!(!same_subnet(Ipv4Addr::new(10, 0, 0, 1), Ipv4Addr::new(10, 0, 0, 2), Ipv4Addr::UNSPECIFIED), "без маски — не подсеть");
    }

    #[test]
    fn explanations_say_what_to_do() {
        let pair = |p| explain(&NAMES, addr(), Purpose::Pair, p, None).unwrap();
        assert_eq!(explain(&NAMES, addr(), Purpose::Pair, Probe::Fine, Some("tun0")), None, "подключение есть — объяснять нечего");
        assert!(pair(Probe::Refused).contains("«Показать код»"));
        let silent = pair(Probe::Silent { ping: Some(false) });
        assert!(silent.starts_with("Устройство 192.168.0.236 не отвечает в сети, даже на пинг."), "{silent}");
        assert!(silent.contains("изоляция клиентов") && silent.contains("точку доступа"), "{silent}");
        assert!(pair(Probe::Silent { ping: None }).starts_with("Устройство 192.168.0.236 не отвечает."));
        assert_eq!(
            pair(Probe::Silent { ping: Some(true) }),
            "Устройство 192.168.0.236 отвечает в сети, но «Полка» на нём не принимает подключение. На том устройстве выключите VPN, а если это компьютер с Windows — разрешите «Полку» в брандмауэре кнопкой «Разрешить» в разделе «Обмен по Wi-Fi»."
        );
        assert!(pair(Probe::OtherNetwork).contains("в другой сети"));
        let sync = explain(&NAMES, addr(), Purpose::Sync { peer: "Телефон" }, Probe::Refused, None).unwrap();
        assert_eq!(sync, "«Телефон» (192.168.0.236) в сети, но «Полка» там не запущена: откройте её на том устройстве.");
        let vpn = explain(&NAMES, addr(), Purpose::Pair, Probe::Silent { ping: Some(false) }, Some("tun0")).unwrap();
        assert!(vpn.ends_with("На этом устройстве включён VPN («tun0»): выключите его на время обмена или разрешите в нём локальную сеть."), "{vpn}");
    }

    #[test]
    fn firewall_scripts_quote_paths_and_encode() {
        let exe = r"C:\Users\O'Brien\AppData\Local\Полка\polka.exe";
        let s = firewall_allow_script(exe, &firewall_rule(&NAMES));
        assert!(s.contains(r"$p = 'C:\Users\O''Brien\AppData\Local\Полка\polka.exe'"), "{s}");
        assert!(s.contains("-DisplayName 'Полка — обмен по Wi-Fi' -Direction Inbound -Action Allow -Program $p -Profile Any -RemoteAddress LocalSubnet"));
        assert!(firewall_check_script(exe).contains("O''Brien"));
        // -EncodedCommand: base64 от UTF-16LE.
        assert_eq!(ps_encoded("ab"), "YQBiAA==");
        use base64::Engine;
        let back = base64::engine::general_purpose::STANDARD.decode(ps_encoded("Полка")).unwrap();
        let units: Vec<u16> = back.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "Полка");
    }
}
