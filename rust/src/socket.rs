//! Unprivileged ICMPv4 socket (Linux ping socket) with the error queue.

use std::io;
use std::mem;
use std::net::Ipv4Addr;
use std::os::fd::RawFd;
use std::time::Duration;

/// Which queues `poll` reported as readable.
#[derive(Clone, Copy, Debug)]
pub struct Ready {
    pub normal: bool,
    pub error: bool,
}

#[derive(Clone, Debug)]
pub struct ErrorMsg {
    pub offender: Ipv4Addr,
    pub ee_type: u8,
    pub ee_code: u8,
    pub payload: Vec<u8>,
}

/// An `AF_INET`/`SOCK_DGRAM`/`IPPROTO_ICMP` ping socket opened with `IP_RECVERR`.
pub struct IcmpSocket {
    fd: RawFd,
}

const CMSG_HDR_LEN: usize = 16;

impl IcmpSocket {
    pub fn open() -> io::Result<Self> {
        // SAFETY: plain syscall with constant arguments; the returned fd is checked.
        let fd = unsafe {
            libc::socket(
                libc::AF_INET,
                libc::SOCK_DGRAM | libc::SOCK_CLOEXEC,
                libc::IPPROTO_ICMP,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let sock = Self { fd };

        let on: libc::c_int = 1;
        // SAFETY: `fd` is a live socket and `on` is a valid c_int of the stated length.
        let rc = unsafe {
            libc::setsockopt(
                fd,
                libc::SOL_IP,
                libc::IP_RECVERR,
                (&on as *const libc::c_int).cast(),
                mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if rc < 0 {
            return Err(io::Error::last_os_error());
        }

        Ok(sock)
    }

    pub fn set_ttl(&self, ttl: u32) -> io::Result<()> {
        let ttl =
            libc::c_int::try_from(ttl).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: `self.fd` is a live socket and `ttl` is a valid c_int of the stated length.
        let rc = unsafe {
            libc::setsockopt(
                self.fd,
                libc::SOL_IP,
                libc::IP_TTL,
                (&ttl as *const libc::c_int).cast(),
                mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if rc < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn send(&self, buf: &[u8], to: Ipv4Addr) -> io::Result<usize> {
        let addr = sockaddr_in(to);
        // SAFETY: `buf` and `addr` outlive the call and `addr` is a sockaddr_in of the stated length.
        let n = unsafe {
            libc::sendto(
                self.fd,
                buf.as_ptr().cast(),
                buf.len(),
                0,
                (&addr as *const libc::sockaddr_in).cast(),
                mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            )
        };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(n as usize)
    }

    pub fn poll(&self, timeout: Duration) -> io::Result<Ready> {
        let mut pfd = libc::pollfd {
            fd: self.fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = timeout.as_millis().min(libc::c_int::MAX as u128) as libc::c_int;
        // SAFETY: `pfd` is one valid pollfd and the count matches the slice length.
        let rc = unsafe { libc::poll(&mut pfd, 1, ms) };
        if rc < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Ready {
            normal: pfd.revents & libc::POLLIN != 0,
            error: pfd.revents & libc::POLLERR != 0,
        })
    }

    pub fn recv(&self) -> io::Result<(Ipv4Addr, Vec<u8>)> {
        let mut buf = vec![0u8; 1500];
        // SAFETY: all-zero bytes are a valid `sockaddr_storage` (plain old data).
        let mut name: libc::sockaddr_storage = unsafe { mem::zeroed() };
        let mut iov = libc::iovec {
            iov_base: buf.as_mut_ptr().cast(),
            iov_len: buf.len(),
        };
        // SAFETY: all-zero bytes are a valid `msghdr`; every pointer field is set below.
        let mut msg: libc::msghdr = unsafe { mem::zeroed() };
        msg.msg_name = (&mut name as *mut libc::sockaddr_storage).cast();
        msg.msg_namelen = mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;

        // SAFETY: `msg` describes buffers that outlive the call; the kernel only writes into them.
        let n = unsafe { libc::recvmsg(self.fd, &mut msg, libc::MSG_DONTWAIT) };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        buf.truncate(n as usize);

        let has_name = msg.msg_namelen as usize >= mem::size_of::<libc::sockaddr_in>()
            && name.ss_family as libc::c_int == libc::AF_INET;
        let sender = if has_name {
            // SAFETY: family and length checked above, so this is the sockaddr_in the kernel wrote.
            let sin =
                unsafe { &*(&name as *const libc::sockaddr_storage).cast::<libc::sockaddr_in>() };
            Ipv4Addr::from(sin.sin_addr.s_addr.to_ne_bytes())
        } else {
            Ipv4Addr::UNSPECIFIED
        };

        Ok((sender, buf))
    }

    pub fn recv_error(&self) -> io::Result<ErrorMsg> {
        let mut buf = vec![0u8; 1500];
        let mut control = [0u8; 256];
        let mut iov = libc::iovec {
            iov_base: buf.as_mut_ptr().cast(),
            iov_len: buf.len(),
        };
        // SAFETY: all-zero bytes are a valid `msghdr`; every pointer field is set below.
        let mut msg: libc::msghdr = unsafe { mem::zeroed() };
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = control.len() as _;

        // SAFETY: `msg` describes buffers that outlive the call; the kernel only writes into them.
        let n =
            unsafe { libc::recvmsg(self.fd, &mut msg, libc::MSG_ERRQUEUE | libc::MSG_DONTWAIT) };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        let sent = n as usize;
        let controllen = (msg.msg_controllen as usize).min(control.len());

        let parsed = cmsgs(&control[..controllen])
            .find(|(level, typ, _)| *level == libc::SOL_IP && *typ == libc::IP_RECVERR)
            .and_then(|(_, _, payload)| parse_error_cmsg(payload));
        let Some((ee_type, ee_code, offender)) = parsed else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "no IP_RECVERR control message",
            ));
        };

        Ok(ErrorMsg {
            offender,
            ee_type,
            ee_code,
            payload: buf[..sent].to_vec(),
        })
    }
}

impl Drop for IcmpSocket {
    fn drop(&mut self) {
        // SAFETY: `self.fd` is owned by this socket and closed exactly once here.
        unsafe { libc::close(self.fd) };
    }
}

/// Decode `ee_type`, `ee_code` and the offending address from one `IP_RECVERR` cmsg payload
/// (the bytes after the 16-byte `cmsghdr`).
///
/// Layout: `sock_extended_err` (`ee_type` at 5, `ee_code` at 6), then the `sockaddr_in`
/// offender (family at 16..18, address at 20..24).
pub fn parse_error_cmsg(data: &[u8]) -> Option<(u8, u8, Ipv4Addr)> {
    if data.len() < 24 {
        return None;
    }
    let family = u16::from_ne_bytes([data[16], data[17]]);
    if family != libc::AF_INET as u16 {
        return None;
    }
    Some((
        data[5],
        data[6],
        Ipv4Addr::new(data[20], data[21], data[22], data[23]),
    ))
}

fn sockaddr_in(addr: Ipv4Addr) -> libc::sockaddr_in {
    let mut sin: libc::sockaddr_in = unsafe {
        // SAFETY: all-zero bytes are a valid `sockaddr_in` (plain old data).
        mem::zeroed()
    };
    sin.sin_family = libc::AF_INET as libc::sa_family_t;
    sin.sin_addr.s_addr = u32::from_ne_bytes(addr.octets());
    sin
}

fn cmsg_len(cmsg: &[u8]) -> Option<usize> {
    let len = u64::from_ne_bytes(cmsg.get(..8)?.try_into().ok()?);
    let len = usize::try_from(len).ok()?;
    (len >= CMSG_HDR_LEN).then_some(len)
}

/// Walk a control buffer, yielding `(level, type, payload)` for each well-formed cmsg.
fn cmsgs(buf: &[u8]) -> impl Iterator<Item = (libc::c_int, libc::c_int, &[u8])> {
    let mut rest = buf;
    std::iter::from_fn(move || {
        let len = cmsg_len(rest)?;
        if len > rest.len() {
            return None;
        }
        let (cmsg, tail) = rest.split_at(len);
        let level = i32::from_ne_bytes(cmsg[8..12].try_into().ok()?);
        let typ = i32::from_ne_bytes(cmsg[12..16].try_into().ok()?);
        let aligned = (len + mem::size_of::<usize>() - 1) & !(mem::size_of::<usize>() - 1);
        rest = tail.get(aligned - len..).unwrap_or(&[]);
        Some((level, typ, &cmsg[CMSG_HDR_LEN..]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_time_exceeded_cmsg() {
        let cmsg = [
            0x71, 0, 0, 0, 0x02, 0x0b, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x02, 0, 0, 0, 192, 168, 8, 1,
            0, 0, 0, 0, 0, 0, 0, 0,
        ];
        assert_eq!(
            parse_error_cmsg(&cmsg),
            Some((11, 0, Ipv4Addr::new(192, 168, 8, 1)))
        );
        assert_eq!(parse_error_cmsg(&cmsg[..10]), None);
    }

    #[test]
    fn walks_control_buffer() {
        fn cmsg(level: i32, typ: i32, data: &[u8]) -> Vec<u8> {
            let mut v = ((16 + data.len()) as u64).to_ne_bytes().to_vec();
            v.extend_from_slice(&level.to_ne_bytes());
            v.extend_from_slice(&typ.to_ne_bytes());
            v.extend_from_slice(data);
            while !v.len().is_multiple_of(8) {
                v.push(0);
            }
            v
        }

        let mut buf = cmsg(0, 9, &[1, 2, 3, 4, 5, 6, 7, 8]);
        buf.extend(cmsg(
            0,
            11,
            &[
                0x71, 0, 0, 0, 0x02, 0x0b, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x02, 0, 0, 0, 192, 168,
                8, 1, 0, 0, 0, 0,
            ],
        ));

        let all: Vec<_> = cmsgs(&buf).collect();
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].0, all[0].1, all[0].2.len()), (0, 9, 8));
        assert_eq!(
            parse_error_cmsg(all[1].2),
            Some((11, 0, Ipv4Addr::new(192, 168, 8, 1)))
        );
        assert_eq!(cmsgs(&buf[..8]).count(), 0);
    }
}
