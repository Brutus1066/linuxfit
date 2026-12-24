//! The patterns with which Linux drivers name the devices they are for.
//!
//! A driver says `pci:v00008086d00002723sv*sd*bc*sc*i*`; a device is
//! `pci:v00008086d00002723sv00008086sd00000084bc02sc80i00`. Linux loads every
//! driver whose pattern fits, and so does this, with the same rules as fnmatch.

/// Whether `text` fits `pattern`, which may hold `*`, `?` and `[...]`.
pub fn fits(pattern: &str, text: &str) -> bool {
    let (p, t) = (pattern.as_bytes(), text.as_bytes());
    let (mut i, mut j) = (0, 0);
    // Where to go on when a later part does not fit: after the last `*`, one further.
    let mut back: Option<(usize, usize)> = None;
    while j < t.len() {
        let step = match p.get(i) {
            Some(b'*') => {
                back = Some((i + 1, j));
                i += 1;
                continue;
            }
            Some(b'?') => Some(1),
            Some(b'[') => set(&p[i..], t[j]),
            Some(c) if *c == t[j] => Some(1),
            _ => None,
        };
        match (step, back) {
            (Some(n), _) => {
                i += n;
                j += 1;
            }
            (None, Some((star, from))) => {
                i = star;
                j = from + 1;
                back = Some((star, from + 1));
            }
            (None, None) => return false,
        }
    }
    p[i..].iter().all(|c| *c == b'*')
}

/// The length of the set at the start of `p` when `c` is in it.
fn set(p: &[u8], c: u8) -> Option<usize> {
    let end = p.iter().position(|b| *b == b']')?;
    let inside = &p[1..end];
    let mut k = 0;
    let mut found = false;
    while k < inside.len() {
        if inside.get(k + 1) == Some(&b'-') && k + 2 < inside.len() {
            found |= (inside[k]..=inside[k + 2]).contains(&c);
            k += 3;
        } else {
            found |= inside[k] == c;
            k += 1;
        }
    }
    found.then_some(end + 1)
}

/// Whether the pattern names this one device, and not a whole kind of devices.
pub fn names_the_device(pattern: &str) -> bool {
    let product = match pattern.split_once(':') {
        Some(("pci", rest)) => rest.split_once('d').map(|(_, r)| r),
        Some(("usb", rest)) => rest.split_once('p').map(|(_, r)| r),
        // An ACPI name is one model, or a kind such as PNP0C50. Both are meant exactly.
        Some(_) => return true,
        None => None,
    };
    product.is_some_and(|p| !p.starts_with('*'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_fit_as_in_the_kernel() {
        let wifi = "pci:v00008086d00002723sv00008086sd00000084bc02sc80i00";
        assert!(fits("pci:v00008086d00002723sv*sd*bc*sc*i*", wifi));
        assert!(fits("pci:v*d*sv*sd*bc02sc80i*", wifi));
        assert!(!fits("pci:v00008086d00002723sv*sd00000085*bc*sc*i*", wifi));
        assert!(!fits("pci:v00008086d00002724sv*sd*bc*sc*i*", wifi));

        let usb = "usb:v0BDAp8153d3100dc00dsc00dp00icFFiscFFip00in00";
        assert!(fits("usb:v0BDAp8153d31[0-9]*dc*dsc*dp*ic*isc*ip*in*", usb));
        assert!(fits("usb:v0BDAp8153d3[0-24-9]*dc*dsc*dp*ic*isc*ip*in*", usb));
        assert!(!fits("usb:v0BDAp8153d3[2-9]*dc*dsc*dp*ic*isc*ip*in*", usb));
        assert!(fits("acpi*:PNP0C50:*", "acpi:ELAN0001:PNP0C50:"));
        assert!(!fits("acpi*:PNP0C5:*", "acpi:ELAN0001:PNP0C50:"));
    }

    #[test]
    fn odd_patterns_do_no_harm() {
        assert!(fits("*", ""));
        assert!(fits("", ""));
        assert!(!fits("", "a"));
        assert!(!fits("a[", "ab"));
        assert!(!fits("?", ""));
        assert!(fits("a**b", "ab"));
    }

    #[test]
    fn one_device_or_a_kind() {
        assert!(names_the_device("pci:v00008086d00002723sv*sd*bc*sc*i*"));
        assert!(!names_the_device("pci:v00001002d*sv*sd*bc03sc00i00*"));
        assert!(!names_the_device("usb:v*p*d*dc*dsc*dp*icE0isc01ip01in*"));
        assert!(names_the_device("usb:v8087p0029d*dc*dsc*dp*ic*isc*ip*in*"));
        assert!(!names_the_device("usb:v0489p*d*dc*dsc*dp*icFFisc01ip01in*"));
    }
}
