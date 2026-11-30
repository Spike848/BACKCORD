//! The whole system's UDP receive failures, as the operating system counts
//! them: datagrams dropped on receipt (full buffers, bad checksums) and
//! datagrams to a port nothing listens on, IPv4 and IPv6 together. They
//! cover every program, not only BACKCORD's sockets, which the system
//! doesn't count apart.

/// The datagrams dropped on receipt and those to no port, since the system
/// started, where it says.
pub fn udp_errors() -> Option<(u64, u64)> {
    system()
}

#[cfg(windows)]
fn system() -> Option<(u64, u64)> {
    use windows::Win32::NetworkManagement::IpHelper::{GetUdpStatisticsEx2, MIB_UDPSTATS2};
    // AF_INET and AF_INET6.
    let mut total = None::<(u64, u64)>;
    for family in [2u32, 23] {
        let mut stats = MIB_UDPSTATS2::default();
        // SAFETY: the call fills the structure it's given.
        if unsafe { GetUdpStatisticsEx2(&mut stats, family) } == 0 {
            let (errors, ports) = total.unwrap_or_default();
            total = Some((
                errors + u64::from(stats.dwInErrors),
                ports + u64::from(stats.dwNoPorts),
            ));
        }
    }
    total
}

#[cfg(target_os = "linux")]
fn system() -> Option<(u64, u64)> {
    let ipv4 = std::fs::read_to_string("/proc/net/snmp").ok()?;
    let ipv6 = std::fs::read_to_string("/proc/net/snmp6").unwrap_or_default();
    parse(&ipv4, &ipv6)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn system() -> Option<(u64, u64)> {
    None
}

/// Linux's counts, from /proc/net/snmp's two `Udp:` lines, names then
/// values, and /proc/net/snmp6's `Udp6InErrors` and `Udp6NoPorts`.
#[cfg(any(test, target_os = "linux"))]
fn parse(ipv4: &str, ipv6: &str) -> Option<(u64, u64)> {
    let mut lines = ipv4.lines().filter(|line| line.starts_with("Udp:"));
    let (names, values) = (lines.next()?, lines.next()?);
    let mut errors = None;
    let mut ports = None;
    for (name, value) in names
        .split_whitespace()
        .zip(values.split_whitespace())
        .skip(1)
    {
        match name {
            "InErrors" => errors = value.parse::<u64>().ok(),
            "NoPorts" => ports = value.parse::<u64>().ok(),
            _ => {}
        }
    }
    let (mut errors, mut ports) = (errors?, ports?);
    for line in ipv6.lines() {
        let mut words = line.split_whitespace();
        let (Some(name), Some(value)) = (words.next(), words.next()) else {
            continue;
        };
        let value = value.parse::<u64>().unwrap_or(0);
        match name {
            "Udp6InErrors" => errors += value,
            "Udp6NoPorts" => ports += value,
            _ => {}
        }
    }
    Some((errors, ports))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_linuxs_counts_for_both_families() {
        let ipv4 = "Ip: Forwarding DefaultTTL\nIp: 1 64\n\
            Udp: InDatagrams NoPorts InErrors OutDatagrams RcvbufErrors\n\
            Udp: 1477 3 5 1477 2\n";
        let ipv6 = "Udp6InDatagrams                 \t10\nUdp6NoPorts                     \t1\nUdp6InErrors                    \t2\n";
        assert_eq!(parse(ipv4, ipv6), Some((7, 4)));
        assert_eq!(parse(ipv4, ""), Some((5, 3)));
        assert_eq!(parse("Ip: 1\n", ""), None);
    }
}
