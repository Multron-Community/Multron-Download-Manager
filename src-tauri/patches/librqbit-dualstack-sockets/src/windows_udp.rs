use std::{io, os::windows::io::AsRawSocket};

use socket2::Socket;
use windows_sys::Win32::Networking::WinSock::{
    SIO_UDP_CONNRESET, SIO_UDP_NETRESET, SOCKET, WSAGetLastError, WSAIoctl,
};

pub(crate) fn ignore_unreachable_peers(socket: &Socket) -> io::Result<()> {
    turn_off(socket, SIO_UDP_CONNRESET)?;
    turn_off(socket, SIO_UDP_NETRESET)
}

fn turn_off(socket: &Socket, code: u32) -> io::Result<()> {
    let off: i32 = 0;
    let mut returned = 0u32;
    let result = unsafe {
        WSAIoctl(
            socket.as_raw_socket() as SOCKET,
            code,
            (&raw const off).cast(),
            size_of::<i32>() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
            None,
        )
    };
    if result == 0 {
        return Ok(());
    }
    Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() }))
}
