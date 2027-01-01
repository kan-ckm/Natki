// the command that lets a phone on the same wi-fi reach this computer, for the firewalls that keep it out unasked.
// only ever shown, opening a port is for whoever owns the computer to do. windows asks by itself the first time

use super::{LINK_PORT, PAIR_PORT};
use std::net::Ipv4Addr;

pub(super) async fn command(addrs: &[Ipv4Addr]) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    if tokio::fs::read_to_string("/etc/ufw/ufw.conf").await.is_ok_and(|conf| ufw_is_on(&conf)) {
        return addrs.first().map(|ip| ufw(*ip));
    }
    let firewalld = tokio::task::spawn_blocking(|| std::process::Command::new("systemctl").args(["is-active", "--quiet", "firewalld"]).status().is_ok_and(|s| s.success()));
    firewalld.await.unwrap_or(false).then(firewalld_ports)
}

fn ufw_is_on(conf: &str) -> bool {
    conf.lines().any(|line| line.trim().eq_ignore_ascii_case("ENABLED=yes"))
}

// only for this network, a laptop keeps the rule when it goes to another one
fn ufw(ip: Ipv4Addr) -> String {
    let [a, b, c, _] = ip.octets();
    format!("sudo ufw allow from {a}.{b}.{c}.0/24 to any port {LINK_PORT},{PAIR_PORT} proto tcp")
}

fn firewalld_ports() -> String {
    format!("sudo firewall-cmd --permanent --add-port={LINK_PORT}/tcp --add-port={PAIR_PORT}/tcp && sudo firewall-cmd --reload")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_firewall_that_is_on_needs_opening() {
        assert!(ufw_is_on("# /etc/ufw/ufw.conf\nENABLED=yes\nLOGLEVEL=low\n"));
        assert!(!ufw_is_on("ENABLED=no\n"));
        assert!(!ufw_is_on("# ENABLED=yes\n"));
    }

    #[test]
    fn the_door_opens_to_this_network_alone() {
        assert_eq!(ufw(Ipv4Addr::new(192, 168, 1, 82)), "sudo ufw allow from 192.168.1.0/24 to any port 47801,47802 proto tcp");
    }
}
