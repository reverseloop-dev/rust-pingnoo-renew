//! ICMPv4 echo request/reply build and parse.

pub const ECHO_REQUEST: u8 = 8;
pub const ECHO_REPLY: u8 = 0;

/// Sum of 16-bit little-endian words, folded twice over 16 bits, complemented.
///
/// shortcut: an odd trailing byte adds nothing (the original's `QDataStream`
/// read returns 0 for an incomplete word), which is what the ported test vector
/// pins; upgrade if a spec-conformant RFC 1071 checksum is ever needed.
pub fn checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = data
        .chunks_exact(2)
        .map(|w| u16::from_le_bytes([w[0], w[1]]) as u32)
        .sum();

    sum = (sum >> 16) + (sum & 0xffff);
    sum += sum >> 16;

    !(sum as u16)
}

pub fn echo_request(seq: u16, payload: &[u8]) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(8 + payload.len());
    pkt.push(ECHO_REQUEST);
    pkt.push(0);
    pkt.extend_from_slice(&[0, 0]); // checksum, rewritten by the kernel
    pkt.extend_from_slice(&0u16.to_be_bytes()); // id, rewritten by the kernel
    pkt.extend_from_slice(&seq.to_be_bytes());
    pkt.extend_from_slice(payload);
    pkt
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Echo {
    pub id: u16,
    pub seq: u16,
}

pub fn parse_echo(buf: &[u8]) -> Option<Echo> {
    if buf.len() < 8 || (buf[0] != ECHO_REPLY && buf[0] != ECHO_REQUEST) {
        return None;
    }

    Some(Echo {
        id: u16::from_be_bytes([buf[4], buf[5]]),
        seq: u16::from_be_bytes([buf[6], buf[7]]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_matches_original_vector() {
        assert_eq!(
            checksum(b"This Is A Test Of The ICMP Checksum Routine"),
            0x38D1
        );
    }

    #[test]
    fn echo_request_roundtrip() {
        let pkt = echo_request(7, b"0123456789abcdef");
        assert_eq!(pkt.len(), 24);
        assert_eq!(pkt[0], ECHO_REQUEST);
        assert_eq!(parse_echo(&pkt), Some(Echo { id: 0, seq: 7 }));
    }

    #[test]
    fn parse_echo_rejects_invalid() {
        assert_eq!(parse_echo(&[0u8; 7]), None);
        let mut pkt = echo_request(1, b"");
        pkt[0] = 11;
        assert_eq!(parse_echo(&pkt), None);
    }
}
