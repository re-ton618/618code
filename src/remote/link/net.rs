//! What either end is on the network with: this device's key, and an endpoint that
//! sends as little as can be while nothing is said.
//!
//! What iroh does by itself then, and what is done about it:
//!
//! - Each way between the two carries a sign of life from both ends every 5
//!   seconds, which cannot be set longer: over 15 seconds of silence it gives a
//!   way up. The computer gives its a little sooner ([`COMPUTER_ALIVE`]), so that
//!   the phone, whose silence that ends too, never sends one of its own.
//! - A connection to each relay it uses, with a ping every 15 seconds. The phone
//!   knows only the one its computer is at, so there is never a second.
//! - It tells the lookup every 5 minutes where it is. Nobody looks for a phone:
//!   only the computer does.
//! - It asks the relays how it is seen from outside, twice a minute: 4 MB an hour.
//!   A phone asks only as it comes into a network, for as long as a direct way is
//!   looked for ([`Phone::is_quiet`]), and does without the slower ways to find
//!   out and without asking the router for a port.

use std::fs;
use std::io::{ErrorKind, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use iroh::address_lookup::{DnsAddressLookup, PkarrResolver};
use iroh::endpoint::{
    BindOpts, Builder, NetReportConfig, PortmapperConfig, QuicTransportConfig, VarInt, presets,
};
use iroh::{Endpoint, EndpointAddr, RelayConfig, RelayMode, RelayUrl, SecretKey};

use crate::remote::pairing::{MOST_ADDRESSES, Place};

/// What the two ends of a connection agree to speak.
pub(super) const ALPN: &[u8] = b"618code/phone/1";

/// Where the computer is reached if that is free, so that an address a phone knows
/// is still right after a restart.
const PORT: u16 = 26180;
const COMPUTER_ALIVE: Duration = Duration::from_millis(4_500);
/// How much may be on its way to either end at once, until the way is known to be
/// direct, and then. A public relay passes on some 48 KB a second and lets the
/// rest wait: with more, what the user does would wait behind a picture for as
/// long as five seconds, here for one.
pub(super) const RELAYED_WINDOW: VarInt = VarInt::from_u32(48 * 1024);
pub(super) const DIRECT_WINDOW: VarInt = VarInt::from_u32(1024 * 1024);
/// The file that has this device's key.
const KEY: &str = "device.key";

/// Which network it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Net {
    World,
    /// This computer alone, at a port, for the tests.
    #[cfg(test)]
    Here(u16),
}

/// This device's key, made the first time.
pub(super) fn key(data: &Path) -> Result<SecretKey, String> {
    let path = data.join(KEY);
    let failed =
        |error: std::io::Error| format!("The key of this device could not be kept: {error}.");
    match fs::read(&path) {
        Ok(bytes) => {
            if let Ok(bytes) = <[u8; 32]>::try_from(bytes) {
                return Ok(SecretKey::from_bytes(&bytes));
            }
            log::warn!("the key of this device was damaged, and is made anew");
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "The key of this device could not be read: {error}."
            ));
        }
    }
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("The system gave no randomness for a key: {error}."))?;
    fs::create_dir_all(data).map_err(failed)?;
    // Whole or not at all.
    let new = path.with_extension("new");
    let _ = fs::remove_file(&new);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&new).map_err(failed)?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&new, &path))
        .map_err(failed)?;
    Ok(SecretKey::from_bytes(&bytes))
}

fn unopened(error: &dyn std::fmt::Display) -> String {
    format!("The way to the phone could not be opened: {error}.")
}

/// The computer's endpoint. Whoever connects may speak on one stream, until they
/// are let in.
pub(super) async fn computer(net: Net, key: SecretKey, relay: &str) -> Result<Endpoint, String> {
    let transport = QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(VarInt::from_u32(1))
        .max_concurrent_uni_streams(VarInt::from_u32(0))
        .receive_window(RELAYED_WINDOW)
        .datagram_receive_buffer_size(None)
        .keep_alive_interval(COMPUTER_ALIVE)
        .default_path_keep_alive_interval(COMPUTER_ALIVE)
        .build();
    let builder = |port| {
        let builder = match net {
            Net::World => {
                let builder = Endpoint::builder(presets::N0);
                let relay = own_relay(relay)?;
                let builder = match relay {
                    Some(relay) => builder.relay_mode(RelayMode::custom([relay])),
                    None => builder,
                };
                let four = SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
                let six = SocketAddr::from((Ipv6Addr::UNSPECIFIED, port));
                let builder = builder.clear_ip_transports().bind_addr(four);
                let builder = builder.map_err(|error| unopened(&error))?;
                // Not every computer has the second.
                let may = BindOpts::default().set_is_required(false);
                builder.bind_addr_with_opts(six, may)
            }
            #[cfg(test)]
            Net::Here(at) => {
                let at = if port == 0 { 0 } else { at };
                here().bind_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, at)))
            }
        };
        let builder = builder.map_err(|error| unopened(&error))?;
        let builder = builder.secret_key(key.clone()).alpns(vec![ALPN.to_vec()]);
        Ok::<_, String>(builder.transport_config(transport.clone()))
    };
    match builder(PORT)?.bind().await {
        Ok(endpoint) => Ok(endpoint),
        // Something else is there.
        Err(_) => builder(0)?.bind().await.map_err(|error| unopened(&error)),
    }
}

/// A phone's endpoint.
pub(super) struct Phone {
    pub(super) endpoint: Endpoint,
    /// Where the computer was, as it was made.
    pub(super) relay: Option<String>,
    /// Those it asks how it is seen.
    asks: Vec<Arc<RelayConfig>>,
    /// Its own addresses in the network it is in.
    is_at: [Option<IpAddr>; 2],
}

impl Phone {
    /// Asks nobody any more how it is seen. What it is connected by stays: a relay
    /// is used without being asked.
    pub(super) async fn is_quiet(&self) {
        for relay in &self.asks {
            self.endpoint.remove_relay(&relay.url).await;
        }
    }

    /// Finds out in which network it is, and says whether that is another. That it
    /// is in none for a moment is no other. On Android iroh does not see that by
    /// itself.
    pub(super) async fn looks_around(&mut self) -> bool {
        let now = is_at();
        let moved = now != self.is_at && now.iter().any(Option::is_some);
        if moved {
            self.is_at = now;
            for relay in &self.asks {
                let url = relay.url.clone();
                self.endpoint.insert_relay(url, Arc::clone(relay)).await;
            }
        }
        self.endpoint.network_change().await;
        moved
    }
}

/// A phone's endpoint, for a computer at this relay.
pub(super) async fn phone(
    net: Net,
    key: SecretKey,
    relay: Option<String>,
) -> Result<Phone, String> {
    let transport = QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(VarInt::from_u32(0))
        .max_concurrent_uni_streams(VarInt::from_u32(0))
        .receive_window(RELAYED_WINDOW)
        .datagram_receive_buffer_size(None)
        .build();
    let known = relay.as_ref().and_then(|relay| relay.parse().ok());
    let relays = match net {
        Net::World => known.map_or(RelayMode::Default, |relay: RelayUrl| {
            RelayMode::custom([relay])
        }),
        #[cfg(test)]
        Net::Here(_) => RelayMode::Disabled,
    };
    let asks = relays.relay_map().relays();
    let builder = match net {
        Net::World => Endpoint::builder(presets::Minimal)
            .relay_mode(relays)
            .address_lookup(PkarrResolver::n0_dns())
            .address_lookup(DnsAddressLookup::n0_dns())
            .portmapper_config(PortmapperConfig::Disabled)
            .net_report_config(NetReportConfig::minimal()),
        #[cfg(test)]
        Net::Here(_) => here()
            .bind_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .map_err(|error| unopened(&error))?,
    };
    let builder: Builder = builder.secret_key(key).transport_config(transport);
    let endpoint = builder.bind().await.map_err(|error| unopened(&error))?;
    Ok(Phone {
        endpoint,
        relay,
        asks,
        is_at: is_at(),
    })
}

#[cfg(test)]
fn here() -> Builder {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .portmapper_config(PortmapperConfig::Disabled)
        .net_report_config(NetReportConfig::minimal())
        .clear_ip_transports()
}

/// The user's own relay, if they set one.
fn own_relay(relay: &str) -> Result<Option<RelayUrl>, String> {
    let relay = relay.trim();
    if relay.is_empty() {
        return Ok(None);
    }
    let whole = if relay.contains("://") {
        relay.to_owned()
    } else {
        format!("https://{relay}")
    };
    let url = whole.parse::<RelayUrl>().ok();
    let url = url.filter(|url| url.scheme().starts_with("http") && url.host().is_some());
    let wrong = || format!("\u{201c}{relay}\u{201d} is not the address of a relay.");
    url.map(Some).ok_or_else(wrong)
}

/// This computer's own address in the network it goes out by. Nothing is sent to
/// find that out.
fn goes_out_by(from: IpAddr, to: IpAddr) -> Option<IpAddr> {
    let socket = UdpSocket::bind((from, 0)).ok()?;
    socket.connect((to, 9)).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// This device's own addresses, of either kind.
fn is_at() -> [Option<IpAddr>; 2] {
    let six = Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111);
    [
        goes_out_by(
            Ipv4Addr::UNSPECIFIED.into(),
            Ipv4Addr::new(1, 1, 1, 1).into(),
        ),
        goes_out_by(Ipv6Addr::UNSPECIFIED.into(), six.into()),
    ]
}

/// Where the endpoint is found, as a phone is told: the network it goes out by
/// first, then how it is seen from outside.
pub(super) fn place(at: &EndpointAddr) -> Place {
    let [four, six] = is_at();
    let mut addresses: Vec<_> = at.ip_addrs().copied().collect();
    addresses.sort_by_key(|address| match address.ip() {
        ip if Some(ip) == four => 0,
        IpAddr::V4(ip) if !is_inner(ip) => 1,
        ip if Some(ip) == six => 2,
        IpAddr::V4(_) => 3,
        IpAddr::V6(_) => 4,
    });
    addresses.truncate(MOST_ADDRESSES);
    Place {
        relay: at.relay_urls().next().map(ToString::to_string),
        addresses,
    }
}

/// It is one of a network behind a router, or of a program's on this computer.
fn is_inner(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local() || ip.is_loopback()
}
