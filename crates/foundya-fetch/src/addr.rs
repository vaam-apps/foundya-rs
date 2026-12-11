//! The address rule: which addresses and names a page may not be fetched from.
//!
//! Built in: loopback, private, shared, link-local (cloud metadata), unique-local, multicast, reserved and documentation
//! ranges, the v4 inside a v6 (mapped, NAT64, 6to4), Teredo, and Azure's wire server. A deployment adds ranges of its own
//! (`fetch.refuse_ranges`: a pod or service range that is not in a private block) and name suffixes (`fetch.refuse_names`).
//! Names of the cluster are refused by their shape, before any lookup: a single label (`kubernetes`, which a search domain
//! would complete), any name with an `svc` label, and the suffixes `.cluster.local`, `.local`, `.localhost`, `.internal`,
//! `.localdomain` and `.home.arpa`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Why an address may not be fetched, or `None` when it may. The same words are said to the model.
#[must_use]
pub fn refusal(ip: IpAddr) -> Option<&'static str> {
    match ip {
        IpAddr::V4(v4) => refusal_v4(v4),
        IpAddr::V6(v6) => refusal_v6(v6),
    }
}

fn refusal_v4(ip: Ipv4Addr) -> Option<&'static str> {
    let [a, b, c, _] = ip.octets();
    Some(match (a, b, c) {
        (0, _, _) => "an unspecified address",
        (10, _, _) | (172, 16..=31, _) | (192, 168, _) => "a private network address",
        (100, 64..=127, _) => "a shared (carrier-grade) address",
        (127, _, _) => "this computer's own address",
        (169, 254, _) => "a link-local address (cloud metadata lives here)",
        (192, 0, 2) | (198, 51, 100) | (203, 0, 113) => "a documentation address",
        (198, 18 | 19, _) => "a benchmarking address",
        (224..=239, _, _) => "a multicast address",
        (192, 0, 0) | (240..=255, _, _) => "a reserved address",
        // The Azure host's wire server and metadata: a public number that answers to the host.
        (168, 63, 129) if ip.octets()[3] == 16 => "a cloud metadata address",
        _ => return None,
    })
}

fn refusal_v6(ip: Ipv6Addr) -> Option<&'static str> {
    if ip.is_unspecified() {
        return Some("an unspecified address");
    }
    if ip.is_loopback() {
        return Some("this computer's own address");
    }
    let s = ip.segments();
    // A v4 inside a v6: the v4's rule applies to it.
    if let Some(v4) = ip.to_ipv4_mapped() {
        return refusal_v4(v4);
    }
    let embedded = |hi: u16, lo: u16| Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo));
    // ::a.b.c.d, the retired v4-compatible form: refused whatever it carries.
    if s[..6].iter().all(|x| *x == 0) {
        return Some("a retired IPv4-compatible address");
    }
    // ::ffff:0:a.b.c.d (v4-translated) and 64:ff9b::/96 (NAT64, how a network with no v4 reaches one): the v4 they
    // carry decides, so a public site stays reachable there.
    if (s[..4].iter().all(|x| *x == 0) && s[4] == 0xffff && s[5] == 0)
        || (s[0] == 0x64 && s[1] == 0xff9b && s[2..6].iter().all(|x| *x == 0))
    {
        return refusal_v4(embedded(s[6], s[7]));
    }
    // 64:ff9b:1::/48, local-use NAT64.
    if s[0] == 0x64 && s[1] == 0xff9b && s[2] == 1 {
        return Some("a local NAT64 address");
    }
    // 2002::/16, 6to4: the v4 it carries is the next two groups, and decides.
    if s[0] == 0x2002 {
        return refusal_v4(embedded(s[1], s[2]));
    }
    Some(match () {
        // fe80::/10.
        () if s[0] & 0xffc0 == 0xfe80 => "a link-local address",
        // fec0::/10, the retired site-local range.
        () if s[0] & 0xffc0 == 0xfec0 => "a site-local address",
        // fc00::/7: unique-local (cloud metadata, fd00:ec2::254, lives here).
        () if s[0] & 0xfe00 == 0xfc00 => "a unique-local address (cloud metadata lives here)",
        () if s[0] & 0xff00 == 0xff00 => "a multicast address",
        // 100::/64, the discard prefix.
        () if s[0] == 0x0100 && s[1..4].iter().all(|x| *x == 0) => "a discard address",
        // 2001::/32, Teredo: it hides the v4 it tunnels to.
        () if s[0] == 0x2001 && s[1] == 0 => "a Teredo address",
        // 2001:db8::/32, and 3fff::/20, the second documentation block.
        () if (s[0] == 0x2001 && s[1] == 0x0db8) || (s[0] == 0x3fff && s[1] & 0xf000 == 0) => {
            "a documentation address"
        }
        // 2001:2::/48, benchmarking.
        () if s[0] == 0x2001 && s[1] == 2 && s[2] == 0 => "a benchmarking address",
        // 2001:10::/28, ORCHID, a retired range of non-routable identifiers.
        () if s[0] == 0x2001 && s[1] & 0xfff0 == 0x0010 => "a retired ORCHID address",
        // 2001:20::/28, ORCHIDv2: identifiers, not routable.
        () if s[0] == 0x2001 && s[1] & 0xfff0 == 0x0020 => "an ORCHIDv2 address",
        // 5f00::/16, segment-routing SIDs: internal to an operator's network.
        () if s[0] == 0x5f00 => "a segment-routing address",
        () => return None,
    })
}

/// A range of addresses: `10.96.0.0/12`, `fd00::/8`, or one address (`/32`, `/128` implied).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    net: IpAddr,
    bits: u8,
}

impl Cidr {
    /// Reads `text`. It names no value in its error.
    ///
    /// # Errors
    /// [`InvalidRange`] when `text` is not an address, with an optional `/prefix` that fits the family.
    pub fn parse(text: &str) -> Result<Self, InvalidRange> {
        let (addr, bits) = match text.trim().split_once('/') {
            Some((addr, bits)) => (addr, Some(bits)),
            None => (text.trim(), None),
        };
        let net: IpAddr = addr.parse().map_err(|_| InvalidRange)?;
        let max: u8 = if net.is_ipv4() { 32 } else { 128 };
        let bits = match bits {
            Some(bits) => bits.parse::<u8>().map_err(|_| InvalidRange)?,
            None => max,
        };
        if bits > max {
            return Err(InvalidRange);
        }
        Ok(Self { net, bits })
    }

    /// Whether `ip` is in the range. A v4 is never in a v6 range, nor the reverse.
    #[must_use]
    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.net, ip) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                let mask = u32::MAX.checked_shl(32 - u32::from(self.bits)).unwrap_or(0);
                u32::from(net) & mask == u32::from(ip) & mask
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                let mask = u128::MAX
                    .checked_shl(128 - u32::from(self.bits))
                    .unwrap_or(0);
                u128::from(net) & mask == u128::from(ip) & mask
            }
            _ => false,
        }
    }
}

/// A range that is not one. The text it refused is not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not an address or a range such as 10.96.0.0/12")]
pub struct InvalidRange;

/// The v4 an address carries, when it is a form of one: mapped, translated, NAT64 or 6to4.
fn carried(ip: IpAddr) -> Option<Ipv4Addr> {
    let IpAddr::V6(v6) = ip else { return None };
    let seg = v6.segments();
    let join = |hi: u16, lo: u16| Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo));
    if let Some(v4) = v6.to_ipv4_mapped() {
        return Some(v4);
    }
    let zeros4 = seg[..4].iter().all(|x| *x == 0);
    if (zeros4 && seg[4] == 0xffff && seg[5] == 0)
        || (seg[0] == 0x64 && seg[1] == 0xff9b && seg[2..6].iter().all(|x| *x == 0))
    {
        return Some(join(seg[6], seg[7]));
    }
    (seg[0] == 0x2002).then(|| join(seg[1], seg[2]))
}

/// What a deployment adds to the built-in rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    /// More ranges to refuse (the pod and service ranges that are not in a private block).
    pub refuse_ranges: Vec<Cidr>,
    /// More name suffixes to refuse, each matching the name itself and every name below it: `corp.example`.
    pub refuse_names: Vec<String>,
    /// The most pages read at once, all callers together. More are answered "busy".
    pub max_concurrent: usize,
    /// The most pages one caller (the key the server derives from the request) reads at once.
    pub max_per_caller: usize,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            refuse_ranges: Vec::new(),
            refuse_names: Vec::new(),
            max_concurrent: 8,
            max_per_caller: 2,
        }
    }
}

impl Policy {
    /// Why `ip` may not be fetched from, or `None`: the built-in rule, then the deployment's ranges (also on the v4 an
    /// address carries).
    #[must_use]
    pub fn address(&self, ip: IpAddr) -> Option<&'static str> {
        if let Some(why) = refusal(ip) {
            return Some(why);
        }
        let carried = carried(ip).map(IpAddr::V4);
        self.refuse_ranges
            .iter()
            .any(|range| range.contains(ip) || carried.is_some_and(|v4| range.contains(v4)))
            .then_some("in a range this deployment refuses")
    }

    /// Why a host name may not be looked up at all, or `None`. An address written as such is not a name.
    #[must_use]
    pub fn name(&self, name: &str) -> Option<&'static str> {
        let name = name.trim_end_matches('.').to_ascii_lowercase();
        if !name.contains('.') {
            return Some("a name with no domain, which a cluster would complete");
        }
        const SUFFIXES: [&str; 6] = [
            ".cluster.local",
            ".local",
            ".localhost",
            ".internal",
            ".localdomain",
            ".home.arpa",
        ];
        if name.split('.').any(|label| label == "svc") || SUFFIXES.iter().any(|s| name.ends_with(s))
        {
            return Some("a name inside a cluster or a private network");
        }
        self.refuse_names
            .iter()
            .any(|suffix| {
                let suffix = suffix.trim_matches('.').to_ascii_lowercase();
                name == suffix || name.ends_with(&format!(".{suffix}"))
            })
            .then_some("a name this deployment refuses")
    }
}
