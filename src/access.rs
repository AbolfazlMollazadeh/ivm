//! Is the panel reachable, and if HTTPS is the problem, what to do: checks
//! before a certificate request, `ivm tls check`, the proof after a
//! certificate change, and the temporary HTTP access (`ivm web http`).

use std::net::{IpAddr, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

use crate::app::exit;
use crate::cli::{HttpAction, err, fail, out};
use crate::config::{Config, TlsMode};
use crate::domain::UnixMillis;
use crate::netdetect;
use crate::ops;
use crate::tui::{self, Tone};
use crate::web::plain::{self, Recovery};
use crate::webpanel;

// -------------------------------------------------------------- findings

pub struct Finding {
    pub name: &'static str,
    /// `None`: worth knowing, not wrong by itself.
    pub ok: Option<bool>,
    pub text: String,
}

fn finding(name: &'static str, ok: Option<bool>, text: impl Into<String>) -> Finding {
    Finding {
        name,
        ok,
        text: text.into(),
    }
}

fn join(v: &[IpAddr]) -> String {
    v.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Compare the addresses a domain points to with the addresses of this host.
fn dns_findings(host: &str, dns: &[IpAddr], own: &[IpAddr]) -> Vec<Finding> {
    let (a, aaaa): (Vec<IpAddr>, Vec<IpAddr>) = dns.iter().partition(|i| i.is_ipv4());
    if dns.is_empty() {
        return vec![finding(
            "dns",
            Some(false),
            format!(
                "{host} has no A or AAAA record. Create an A record that points to this server"
            ),
        )];
    }
    let mut v = Vec::new();
    let foreign =
        |l: &[IpAddr]| -> Vec<IpAddr> { l.iter().filter(|i| !own.contains(i)).copied().collect() };
    let own4: Vec<IpAddr> = own.iter().filter(|i| i.is_ipv4()).copied().collect();
    let (f4, f6) = (foreign(&a), foreign(&aaaa));
    if a.is_empty() {
        v.push(finding(
            "dns A",
            None,
            format!("{host} has no A record; devices without IPv6 cannot open it"),
        ));
    } else if own4.is_empty() {
        v.push(finding(
            "dns A",
            None,
            format!(
                "{host} -> {}; the public address of this server could not be found out to compare",
                join(&a)
            ),
        ));
    } else if f4.is_empty() {
        v.push(finding(
            "dns A",
            Some(true),
            format!("{host} -> {}", join(&a)),
        ));
    } else {
        v.push(finding("dns A", Some(false), format!("{host} -> {}, but this server is {}. Correct the A record (a proxy such as a CDN must pass port 80 through)", join(&f4), join(&own4))));
    }
    if !f6.is_empty() {
        v.push(finding("dns AAAA", Some(false), format!("{host} -> {}, which is not an address of this server. Let's Encrypt and browsers prefer it: correct or remove the AAAA record", join(&f6))));
    } else if !aaaa.is_empty() {
        v.push(finding(
            "dns AAAA",
            Some(true),
            format!("{host} -> {}", join(&aaaa)),
        ));
    }
    v
}

pub fn resolve(host: &str) -> Vec<IpAddr> {
    let mut v: Vec<IpAddr> = (host, 0u16)
        .to_socket_addrs()
        .map(|i| i.map(|a| a.ip()).collect())
        .unwrap_or_default();
    v.sort();
    v.dedup();
    v
}

fn own_addresses() -> Vec<IpAddr> {
    let mut v: Vec<IpAddr> = netdetect::interface_pairs()
        .into_iter()
        .map(|(_, ip)| ip)
        .collect();
    v.extend(netdetect::detect(true).map(|d| d.ip));
    v
}

/// What usually prevents a public certificate, checked without the CA.
pub fn issuance_findings(host: &str, http_port: u16) -> Vec<Finding> {
    let mut v = Vec::new();
    match host.parse::<IpAddr>() {
        Ok(ip) if !crate::geoip::is_public(ip) => v.push(finding(
            "address",
            None,
            format!("{ip} is private: no public authority can issue a certificate for it"),
        )),
        Ok(ip) => v.push(finding("address", Some(true), format!("{ip} is public"))),
        Err(_) => v.extend(dns_findings(host, &resolve(host), &own_addresses())),
    }
    match ops::port_free(IpAddr::from([0u8, 0, 0, 0]), http_port) {
        Ok(()) => v.push(finding(
            "port 80",
            Some(true),
            format!("port {http_port} is free on this server (whether the Internet reaches it is not visible from here)"),
        )),
        Err(e) => v.push(finding(
            "port 80",
            Some(false),
            format!(
                "port {http_port} is in use by {}. IVM does not stop it. Free the port for the request, or let that web server forward http://{host}/.well-known/acme-challenge/ to 127.0.0.1:8089 and run: sudo ivm tls acme --agree-tos --http-port 8089",
                crate::acme::port_owner(http_port).unwrap_or(e)
            ),
        )),
    }
    if let Some(f) = webpanel::firewall_note(http_port) {
        v.push(finding("firewall", Some(false), f));
    }
    v
}

pub fn print_findings(v: &[Finding], only_problems: bool) {
    for f in v {
        if only_problems && f.ok == Some(true) {
            continue;
        }
        let tone = match f.ok {
            Some(true) => Tone::Good,
            Some(false) => Tone::Bad,
            None => Tone::Warn,
        };
        out(&tui::notice(tone, &format!("{}: {}", f.name, f.text)));
    }
}

/// `::` for a domain that also points to an IPv6 address of this host, so
/// that both kinds of clients reach the panel; it accepts IPv4 as well.
pub fn dual_stack(host: &str) -> bool {
    let v6only = std::fs::read_to_string("/proc/sys/net/ipv6/bindv6only");
    if !v6only.is_ok_and(|s| s.trim() == "0") {
        return false;
    }
    let own: Vec<IpAddr> = netdetect::interface_pairs()
        .into_iter()
        .map(|(_, ip)| ip)
        .collect();
    resolve(host).iter().any(|i| i.is_ipv6() && own.contains(i))
}

// ------------------------------------------------- after a certificate change

/// The SHA-256 a server node has to pin for the installed certificate.
/// `Some(None)`: publicly trusted, no pin.
pub fn installed_pin(cfg: &Config) -> Option<Option<String>> {
    let (chain, _) = crate::tls::load_pem(&cfg.web.cert_path, &cfg.web.key_path).ok()?;
    Some(crate::tls::pin_for(&chain, &cfg.web.public_host))
}

/// Whether browsers accept the installed certificate. This server's own CA
/// never counts, even if somebody added it to this system's trust store.
fn browser_trust(cfg: &Config) -> bool {
    cfg.web.tls_mode != TlsMode::Lab
        && crate::tls::load_pem(&cfg.web.cert_path, &cfg.web.key_path)
            .is_ok_and(|(c, _)| crate::tls::publicly_trusted(&c, &cfg.web.public_host))
}

fn paired_nodes(cfg: &Config) -> usize {
    crate::storage::Db::open(&cfg.database_path(), crate::storage::OpenMode::ReadOnly)
        .ok()
        .and_then(|db| crate::agents::list(db.connection(), UnixMillis::now()).ok())
        .map_or(0, |v| v.len())
}

/// Load a new certificate into the running service and prove that HTTPS works
/// with it. Never reports success without that proof.
pub fn activate(cfg: &Config, pin_before: Option<Option<String>>) -> u8 {
    let pin = installed_pin(cfg);
    let nodes = paired_nodes(cfg);
    if nodes > 0 && pin_before.is_some() && pin != pin_before {
        out(&tui::notice(
            Tone::Warn,
            &format!(
                "{nodes} server node(s) trusted the previous certificate and stay offline until they are reconnected: panel > Nodes > the node > Reconnect, then run the new command on that node."
            ),
        ));
    }
    if !cfg.web.enabled {
        return exit::OK;
    }
    if !ops::service_active() {
        out("A running service loads the certificate within a minute.\n");
        return exit::OK;
    }
    if let Err(e) = ops::systemctl(&["restart", "ivm.service"]) {
        err(&format!("the service did not restart: {e}"));
        return exit::DEGRADED;
    }
    match webpanel::local_check_retry(cfg) {
        Ok(_) if browser_trust(cfg) => {
            out(&tui::notice(
                Tone::Good,
                &format!(
                    "HTTPS works on this server and the certificate is publicly trusted. Open: {}",
                    cfg.web.url()
                ),
            ));
            exit::OK
        }
        Ok(_) => {
            out(&tui::notice(
                Tone::Warn,
                &format!(
                    "HTTPS works on this server, but the certificate is NOT publicly trusted: browsers warn about it. Open: {}",
                    cfg.web.url()
                ),
            ));
            exit::OK
        }
        Err(e) => {
            out(&tui::notice(
                Tone::Bad,
                &format!(
                    "HTTPS does not work yet: {}. Details: sudo ivm tls check",
                    crate::redact::redact(&e)
                ),
            ));
            exit::DEGRADED
        }
    }
}

// --------------------------------------------------------------- tls check

pub fn tls_check(config_path: &Path) -> u8 {
    let cfg = match Config::load(config_path) {
        Ok(c) => c,
        Err(e) => return fail(&e.into()),
    };
    if !cfg.web.enabled {
        out("The web panel is not enabled. Install it: sudo ivm web enable\n");
        return exit::OK;
    }
    let w = &cfg.web;
    let mut v = vec![finding("panel", Some(true), w.url())];
    let mode = match w.tls_mode {
        TlsMode::Lab => "this server's own certificate",
        TlsMode::Import => "imported certificate",
        TlsMode::Acme => "Let's Encrypt (ACME)",
    };
    match ops::cert_summary(&cfg) {
        Ok(s) => v.push(finding(
            "certificate",
            Some(crate::tls::cert_healthy(
                s.not_before_ms,
                s.not_after_ms,
                UnixMillis::now().0,
            )),
            format!(
                "{mode} for {}, valid until {}",
                s.subject_alt_names.join(", "),
                s.not_after
            ),
        )),
        Err(e) => v.push(finding("certificate", Some(false), format!("{mode}: {e}"))),
    }
    match installed_pin(&cfg) {
        Some(Some(p)) if browser_trust(&cfg) => v.push(finding(
            "trust",
            Some(true),
            format!("trusted by this system; server nodes pin SHA-256 {p}"),
        )),
        Some(None) => v.push(finding(
            "trust",
            Some(true),
            "publicly trusted; server nodes need no fingerprint",
        )),
        Some(Some(p)) => v.push(finding(
            "trust",
            None,
            format!("not publicly trusted: browsers warn, and server nodes pin SHA-256 {p}"),
        )),
        None => {}
    }
    match ops::local_https_check(&cfg) {
        Ok(_) => v.push(finding("https", Some(true), "the running panel answers over HTTPS with this certificate")),
        Err(e) => v.push(finding(
            "https",
            Some(false),
            format!("no valid answer from the running panel: {e}. Try: sudo systemctl restart ivm, then journalctl -u ivm -n 50"),
        )),
    }
    if let Some(f) = webpanel::firewall_note(w.port) {
        v.push(finding("firewall", Some(false), f));
    }
    let port = w.acme.as_ref().map_or(80, |a| a.http_port);
    v.extend(
        issuance_findings(&w.public_host, port)
            .into_iter()
            .map(|mut f| {
                // Only what an ACME certificate needs; with another one it is advice.
                if w.tls_mode != TlsMode::Acme && f.ok == Some(false) && !f.name.starts_with("dns")
                {
                    f.ok = None;
                }
                f
            }),
    );
    if w.tls_mode == TlsMode::Acme {
        let st = crate::acme::load_state(&cfg);
        if st.consecutive_failures > 0 {
            v.push(finding(
                "last request",
                Some(false),
                format!(
                    "{} failure(s) in a row: {}",
                    st.consecutive_failures,
                    st.last_error.unwrap_or_default()
                ),
            ));
        }
    }
    if w.tls_mode != TlsMode::Import && ops::systemd_available() {
        let on =
            ops::systemctl(&["is-active", "ivm-renew.timer"]).is_ok_and(|s| s.trim() == "active");
        v.push(finding(
            "renewal",
            Some(on),
            if on {
                "automatic (ivm-renew.timer checks every hour)"
            } else {
                "the renewal timer is off. Run: sudo systemctl enable --now ivm-renew.timer"
            },
        ));
    }
    if let Some(r) = Recovery::load(&cfg) {
        v.push(finding(
            "http access",
            None,
            format!(
                "temporary unencrypted access is on until {} ({})",
                UnixMillis(r.until_ms).to_rfc3339(),
                if r.public {
                    "public"
                } else {
                    "SSH tunnel only"
                }
            ),
        ));
    }
    print_findings(&v, false);
    let bad = v.iter().any(|f| f.ok == Some(false));
    if bad || w.tls_mode == TlsMode::Lab {
        out(
            "\nRepair:\n  Request a trusted certificate:         sudo ivm tls acme --agree-tos\n  Renew an existing one now:             sudo ivm tls renew --force\n  Use this server's own certificate:     sudo ivm tls lab\n  Open the panel without HTTPS (tunnel): sudo ivm web http on\n",
        );
    }
    if bad { exit::DEGRADED } else { exit::OK }
}

// ---------------------------------------------------------------- web http

/// Does the temporary HTTP listener answer with the panel?
fn http_check(cfg: &Config, port: u16) -> Result<(), String> {
    use std::io::{Read, Write};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    write!(
        s,
        "GET {}/api/v1/session HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n",
        cfg.web.base_prefix()
    )
    .map_err(|e| e.to_string())?;
    let mut b = Vec::new();
    let _ = s.read_to_end(&mut b);
    let first = String::from_utf8_lossy(&b)
        .lines()
        .next()
        .unwrap_or("")
        .to_string();
    if first.contains(" 200 ") {
        Ok(())
    } else {
        Err(format!("unexpected response: {first}"))
    }
}

const PUBLIC_RISK: &str = "Public HTTP is NOT encrypted. Anyone on the way between you and this server can read your login code and everything the panel shows, and can take over your session. Prefer the SSH tunnel (sudo ivm web http on). If you use public HTTP anyway, create a new login code afterwards: sudo ivm auth reset";

pub fn http_command(config_path: &Path, a: HttpAction) -> u8 {
    let cfg = match Config::load(config_path) {
        Ok(c) => c,
        Err(e) => return fail(&e.into()),
    };
    match a {
        HttpAction::Status => {
            match Recovery::load(&cfg) {
                Some(r) => out(&format!(
                    "Temporary HTTP access is on until {}: {}\n",
                    UnixMillis(r.until_ms).to_rfc3339(),
                    r.url(&cfg)
                )),
                None => out("Temporary HTTP access is off. The panel uses HTTPS only.\n"),
            }
            exit::OK
        }
        HttpAction::Off => {
            let public = Recovery::load(&cfg).is_some_and(|r| r.public);
            match Recovery::clear(&cfg) {
                Ok(_) => {
                    out("Temporary HTTP access is off. The panel uses HTTPS only.\n");
                    if public {
                        out(
                            "It was public: create a new login code now with sudo ivm auth reset\n",
                        );
                    }
                    exit::OK
                }
                Err(e) => {
                    err(&format!("cannot switch it off: {e} (run it with sudo)"));
                    exit::CONFIG
                }
            }
        }
        HttpAction::On {
            port,
            minutes,
            public,
            accept_risk,
        } => http_on(&cfg, port, minutes, public, accept_risk),
    }
}

pub fn http_on(cfg: &Config, port: Option<u16>, minutes: u32, public: bool, accepted: bool) -> u8 {
    let w = &cfg.web;
    if !w.enabled {
        err("the web panel is not enabled; install it with: sudo ivm web enable");
        return exit::CONFIG;
    }
    if !(1..=plain::MAX_MINUTES).contains(&minutes) {
        err("--minutes must be between 1 and 1440");
        return exit::CONFIG;
    }
    if public && webpanel::access(w) == webpanel::Access::Localhost {
        err("the panel is limited to this server; use the SSH tunnel (without --public)");
        return exit::CONFIG;
    }
    if public && !accepted {
        out(&tui::notice(Tone::Bad, PUBLIC_RISK));
        if !tui::interactive() {
            err("nothing was changed; add --accept-risk to confirm");
            return exit::CONFIG;
        }
        if tui::yes_no(
            crate::cli_i18n::Lang::En,
            "Open the panel over unencrypted public HTTP?",
            "پنل با HTTP عمومی و بدون رمزنگاری باز شود؟",
            false,
        ) != Some(true)
        {
            out("Nothing was changed.\n");
            return exit::OK;
        }
    }
    // An earlier access gives its port back first.
    if Recovery::clear(cfg).unwrap_or(false) {
        std::thread::sleep(Duration::from_millis(2500));
    }
    let any = IpAddr::from([0u8, 0, 0, 0]);
    let usable = |p: u16| p >= 1024 && p != w.port && ops::port_free(any, p).is_ok();
    let port = match port {
        Some(p) if usable(p) => p,
        Some(p) => {
            err(&format!(
                "port {p} cannot be used: choose a free port from 1024 up, not the HTTPS port"
            ));
            return exit::CONFIG;
        }
        None => match (plain::DEFAULT_PORT..plain::DEFAULT_PORT + 40).find(|p| usable(*p)) {
            Some(p) => p,
            None => {
                err("no free port found; choose one with --port");
                return exit::CONFIG;
            }
        },
    };
    // The IP address, also for a domain: browsers that have seen the domain
    // over trusted HTTPS refuse plain HTTP for it (HSTS).
    let host = match w.public_host.parse::<IpAddr>() {
        Ok(ip) => ip.to_string(),
        Err(_) => netdetect::detect(true).map_or(w.public_host.clone(), |d| d.ip.to_string()),
    };
    let r = Recovery {
        port,
        public,
        host: host.clone(),
        until_ms: UnixMillis::now().0 + i64::from(minutes) * 60_000,
    };
    if let Err(e) = r.save(cfg) {
        err(&format!("cannot switch it on: {e} (run it with sudo)"));
        return exit::CONFIG;
    }
    let mut up = Err(String::new());
    for _ in 0..16 {
        std::thread::sleep(Duration::from_millis(500));
        up = http_check(cfg, port);
        if up.is_ok() {
            break;
        }
    }
    if let Err(e) = up {
        let _ = Recovery::clear(cfg);
        err(&format!(
            "the running service did not open port {port} ({e}); nothing was left switched on. Check: sudo systemctl status ivm"
        ));
        return exit::DEGRADED;
    }
    let until = UnixMillis(r.until_ms).to_rfc3339();
    if public {
        out(&tui::notice(Tone::Bad, PUBLIC_RISK));
        out(&format!(
            "\n  Open:  {}\n  Ends:  {until}, or now with: sudo ivm web http off\n",
            r.url(cfg)
        ));
        if let Some(f) = webpanel::firewall_note(port) {
            out(&tui::notice(Tone::Warn, &f));
        }
    } else {
        out(&format!(
            "The panel is ready for an SSH tunnel (encrypted by SSH, not reachable from outside).\n\n  1. On your computer:  ssh -N -L {port}:127.0.0.1:{port} root@{host}\n  2. Open there:        {}\n  Ends: {until}, or now with: sudo ivm web http off\n",
            r.url(cfg)
        ));
    }
    exit::OK
}

/// After a failed certificate request during installation: HTTPS with this
/// server's own certificate stays, and the operator may choose more. Nothing
/// is ever downgraded without that choice.
pub fn offer_recovery(cfg: &Config) {
    let running = ops::service_active();
    if !tui::interactive() || !running {
        out(&tui::notice(
            Tone::Plain,
            "If a browser refuses the panel: sudo ivm web http on opens it for one hour through an SSH tunnel. HTTPS is never replaced by HTTP on its own.",
        ));
        return;
    }
    out(
        "\n  How do you want to open the panel until a trusted certificate is issued?\n\n    1  HTTPS with this server's own certificate; the browser warns once (recommended)\n    2  Also through an SSH tunnel, for one hour (encrypted by SSH)\n    3  Also over public HTTP, for one hour (NOT encrypted)\n",
    );
    let c = tui::ask_valid(
        crate::cli_i18n::Lang::En,
        "Choose",
        "انتخاب",
        Some("1"),
        |a| match a.trim() {
            x @ ("1" | "2" | "3") => Ok(x.to_string()),
            _ => Err("Enter 1, 2 or 3.".into()),
        },
    );
    match c.as_deref() {
        Some("2") => drop(http_on(cfg, None, 60, false, false)),
        Some("3") => drop(http_on(cfg, None, 60, true, false)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ips(l: &[&str]) -> Vec<IpAddr> {
        l.iter().map(|s| s.parse().unwrap()).collect()
    }

    #[test]
    fn dns_records_are_compared_with_this_host() {
        let own = ips(&["192.0.2.10", "2001:db8::10"]);
        let f = |dns: &[&str]| -> Vec<(&'static str, Option<bool>)> {
            dns_findings("panel.example.com", &ips(dns), &own)
                .iter()
                .map(|f| (f.name, f.ok))
                .collect()
        };
        assert_eq!(f(&[]), [("dns", Some(false))]);
        assert_eq!(f(&["192.0.2.10"]), [("dns A", Some(true))]);
        assert_eq!(f(&["198.51.100.1"]), [("dns A", Some(false))]);
        assert_eq!(
            f(&["192.0.2.10", "2001:db8::99"]),
            [("dns A", Some(true)), ("dns AAAA", Some(false))]
        );
        assert_eq!(
            f(&["192.0.2.10", "2001:db8::10"]),
            [("dns A", Some(true)), ("dns AAAA", Some(true))]
        );
        assert_eq!(
            f(&["2001:db8::10"]),
            [("dns A", None), ("dns AAAA", Some(true))]
        );
    }
}
