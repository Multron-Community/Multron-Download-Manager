use std::sync::atomic::{AtomicU8, Ordering};

use socket2::Socket;

static DSCP: AtomicU8 = AtomicU8::new(0);

pub fn set_dscp(dscp: u8) {
    DSCP.store(dscp.min(63), Ordering::Relaxed);
}

pub(crate) fn mark(socket: &Socket, is_v6: bool) {
    let class = u32::from(DSCP.load(Ordering::Relaxed)) << 2;
    if class == 0 {
        return;
    }
    if !is_v6 {
        if let Err(e) = socket.set_tos_v4(class) {
            tracing::debug!("could not set the DSCP value: {e:#}");
        }
        return;
    }
    #[cfg(unix)]
    {
        if let Err(e) = socket.set_tclass_v6(class) {
            tracing::debug!("could not set the DSCP value: {e:#}");
        }
        let _ = socket.set_tos_v4(class);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use socket2::{Domain, Type};

    #[test]
    fn sockets_carry_the_chosen_dscp_value() {
        let make = |d| super::Socket::new(d, Type::DGRAM, None).unwrap();
        super::set_dscp(200);
        let (v4, v6) = (make(Domain::IPV4), make(Domain::IPV6));
        super::mark(&v4, false);
        super::mark(&v6, true);
        super::set_dscp(0);
        assert_eq!(v4.tos_v4().unwrap(), 63 << 2);
        assert_eq!(v6.tclass_v6().unwrap(), 63 << 2);
    }
}
