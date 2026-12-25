mod bind_device;
mod connect;
mod dscp;
mod error;
mod multicast;
mod traits;
#[cfg(windows)]
mod windows_udp;
pub use error::{Error, Result};

use crate::socket::MaybeDualstackSocket;

pub mod addr;
pub mod socket;

pub type TcpListener = MaybeDualstackSocket<tokio::net::TcpListener>;
pub type UdpSocket = MaybeDualstackSocket<tokio::net::UdpSocket>;
pub use bind_device::BindDevice;
pub use connect::{ConnectOpts, tcp_connect};
pub use dscp::set_dscp;
pub use multicast::{MulticastOpts, MulticastUdpSocket};
pub use socket::BindOpts;
pub use traits::PollSendToVectored;

#[cfg(feature = "axum")]
pub use socket::axum::WrappedSocketAddr;
