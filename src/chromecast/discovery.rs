use super::Device;
use mdns_sd::{IfKind, RecvTimeoutError, ResolvedService, ServiceDaemon, ServiceEvent};
use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

const SERVICE: &str = "_googlecast._tcp.local.";
const SEARCH_TIME: Duration = Duration::from_secs(4);
const SEARCH_ERROR: &str =
    "Det gick inte att söka efter Chromecast i det lokala nätverket. Prova att ange IP-adressen.";

pub(super) fn allowed_ip(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local()
}

// Run once per user request on the Cast worker. Dropping a ServiceDaemon
// handle alone does not stop its thread or release the multicast sockets.
pub(super) fn discover() -> Result<Vec<Device>, String> {
    let daemon = ServiceDaemon::new().map_err(|_| SEARCH_ERROR)?;
    let result = browse(&daemon);
    let _ = daemon.shutdown();
    result.map_err(|_| SEARCH_ERROR.to_owned())
}

fn browse(daemon: &ServiceDaemon) -> mdns_sd::Result<Vec<Device>> {
    daemon.disable_interface(IfKind::IPv6)?;
    let events = daemon.browse(SERVICE)?;
    let deadline = Instant::now() + SEARCH_TIME;
    let mut instances = BTreeMap::new();
    while Instant::now() < deadline {
        match events.recv_deadline(deadline) {
            Ok(ServiceEvent::ServiceResolved(info)) => {
                let key = info.fullname.to_ascii_lowercase();
                if let Some(device) = receiver(&info) {
                    instances.insert(key, device);
                } else {
                    instances.remove(&key);
                }
            }
            Ok(ServiceEvent::ServiceRemoved(_, fullname)) => {
                instances.remove(&fullname.to_ascii_lowercase());
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => return Err(mdns_sd::Error::DaemonShutdown),
        }
    }
    Ok(unique_devices(instances.into_values()))
}

fn receiver(info: &ResolvedService) -> Option<Device> {
    // Cast TXT "ca" is a bitmask. Hide audio-only speakers and groups,
    // while still listing older receivers that omit their capabilities.
    let capabilities = info
        .get_property_val_str("ca")
        .and_then(|s| s.parse::<u32>().ok());
    if info.port < 1024 || capabilities.is_some_and(|bits| bits & 0b101 == 0b100) {
        return None;
    }
    let ip = info
        .get_addresses_v4()
        .into_iter()
        .filter(|&ip| allowed_ip(ip))
        .min_by_key(|ip| (ip.is_link_local(), *ip))?;
    let instance = mdns_sd::instance_name_unescaped(&info.fullname);
    let name = ["fn", "md"]
        .into_iter()
        .filter_map(|key| info.get_property_val_str(key))
        .chain([instance.as_str(), "Chromecast"])
        .map(str::trim)
        .find(|s| !s.is_empty() && !s.chars().any(char::is_control))?;
    Some(Device {
        name: name.chars().take(80).collect(),
        addr: (ip, info.port).into(),
    })
}

fn unique_devices(devices: impl Iterator<Item = Device>) -> Vec<Device> {
    let mut list: Vec<_> = devices.collect();
    list.sort_by_key(|d| d.addr);
    list.dedup_by_key(|d| d.addr);
    list.sort_by_cached_key(|d| d.name.to_lowercase());
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdns_sd::ServiceInfo;

    fn service(addresses: &str, txt: &[(&str, &str)]) -> ResolvedService {
        ServiceInfo::new(SERVICE, "TV 1.2", "tv.local.", addresses, 8009, txt)
            .unwrap()
            .as_resolved_service()
    }

    #[test]
    fn prefers_lan_address_and_friendly_name() {
        let info = service(
            "169.254.1.1,192.168.10.8,127.0.0.1,2001:db8::1",
            &[("ca", "5"), ("md", "TV"), ("fn", " Kök ")],
        );
        let device = receiver(&info).unwrap();
        assert_eq!(device.name, "Kök");
        assert_eq!(device.addr, "192.168.10.8:8009".parse().unwrap());
        let info = service("169.254.8.2", &[]);
        assert_eq!(receiver(&info).unwrap().name, "TV 1.2");
    }

    #[test]
    fn ignores_non_lan_targets_and_audio_only_speakers() {
        for ip in ["127.0.0.1", "0.0.0.0", "224.0.0.251", "203.0.113.1", "::1"] {
            assert!(receiver(&service(ip, &[])).is_none());
        }
        assert!(receiver(&service("10.0.0.1", &[("ca", "12")])).is_none());
        let mut info = service("10.0.0.1", &[]);
        info.port = 443;
        assert!(receiver(&info).is_none());
    }

    #[test]
    fn collapses_repeated_announcements_but_keeps_same_named_tvs() {
        let a = receiver(&service("10.0.0.1", &[("fn", "TV")])).unwrap();
        let b = receiver(&service("10.0.0.2", &[("fn", "TV")])).unwrap();
        let c = receiver(&service("10.0.0.3", &[("fn", "\n"), ("md", "Hub")])).unwrap();
        let list = unique_devices([b.clone(), a.clone(), a.clone(), c.clone()].into_iter());
        assert_eq!(list, [c, a, b]);
    }
}
