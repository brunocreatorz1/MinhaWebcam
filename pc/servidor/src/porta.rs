//! Abre as portas de rede sem deixar outro programa do PC "pegar carona".

use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, UdpSocket};

use socket2::{Domain, Protocol, Socket, Type};

/// No Windows, SO_EXCLUSIVEADDRUSE impede que outro programa use a mesma porta.
#[cfg(windows)]
fn exclusivo(socket: &Socket) -> io::Result<()> {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{SO_EXCLUSIVEADDRUSE, SOL_SOCKET, setsockopt};

    let ligado: i32 = 1;
    // SAFETY: o socket esta aberto e `ligado` vive durante a chamada.
    let resultado = unsafe {
        setsockopt(
            socket.as_raw_socket() as usize,
            SOL_SOCKET,
            SO_EXCLUSIVEADDRUSE,
            (&raw const ligado).cast(),
            size_of::<i32>() as i32,
        )
    };
    if resultado != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn exclusivo(_socket: &Socket) -> io::Result<()> {
    Ok(())
}

fn preparar(tipo: Type, protocolo: Protocol, porta: u16) -> io::Result<Socket> {
    let socket = Socket::new(Domain::IPV4, tipo, Some(protocolo))?;
    exclusivo(&socket)?;
    let endereco = SocketAddr::from((Ipv4Addr::UNSPECIFIED, porta));
    socket.bind(&endereco.into())?;
    Ok(socket)
}

pub fn tcp(porta: u16) -> io::Result<TcpListener> {
    let socket = preparar(Type::STREAM, Protocol::TCP, porta)?;
    socket.listen(16)?;
    Ok(socket.into())
}

/// Porta livre para o video, com folga para um keyframe inteiro de uma vez.
pub fn udp_video() -> io::Result<UdpSocket> {
    let socket = preparar(Type::DGRAM, Protocol::UDP, 0)?;
    socket.set_recv_buffer_size(4 * 1024 * 1024)?;
    Ok(socket.into())
}

pub fn udp(porta: u16) -> io::Result<UdpSocket> {
    Ok(preparar(Type::DGRAM, Protocol::UDP, porta)?.into())
}
