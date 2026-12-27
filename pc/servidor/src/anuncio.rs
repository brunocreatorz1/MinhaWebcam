//! Anuncio por mDNS: o "quadro de avisos" da rede local. O PC publica que
//! oferece o servico `_minhawebcam._tcp`, e o celular encontra sozinho.
//! E o segundo caminho de descoberta, junto com o broadcast UDP.

use std::collections::BTreeSet;
use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};

use crate::descoberta::nome_seguro;
use crate::rede::enderecos_locais;

const SERVICO: &str = "_minhawebcam._tcp.local.";
/// De quanto em quanto tempo conferimos se o PC mudou de rede.
const CONFERIR: Duration = Duration::from_secs(5);

fn descrever(nome: &str, ips: &[Ipv4Addr], porta: u16) -> io::Result<ServiceInfo> {
    let nome = nome_seguro(nome);
    // Cada parte de um nome de rede tem no maximo 63 letras. `nome_seguro`
    // so deixa ASCII, entao cortar por posicao e seguro.
    let curto = &nome[..nome.len().min(50)];
    let ips: Vec<IpAddr> = ips.iter().copied().map(IpAddr::V4).collect();
    ServiceInfo::new(
        SERVICO,
        curto,
        &format!("{curto}-minhawebcam.local."),
        &ips[..],
        porta,
        &[("v", "1")][..],
    )
    .map_err(io::Error::other)
}

fn ligar() -> io::Result<ServiceDaemon> {
    let daemon = ServiceDaemon::new().map_err(io::Error::other)?;
    // O PC so aceita IPv4.
    daemon
        .disable_interface(IfKind::IPv6)
        .map_err(io::Error::other)?;
    Ok(daemon)
}

/// Mantem o anuncio no ar, atualizando quando o IP do PC muda.
pub fn anunciar(nome: String, porta: u16) -> io::Result<()> {
    let daemon = ligar()?;
    std::thread::spawn(move || {
        let mut anunciados: Vec<Ipv4Addr> = Vec::new();
        let mut registrado: Option<String> = None;
        loop {
            let atuais = enderecos_locais();
            if atuais != anunciados {
                if let Some(antigo) = registrado.take() {
                    let _ = daemon.unregister(&antigo);
                }
                if !atuais.is_empty() {
                    match descrever(&nome, &atuais, porta) {
                        Ok(info) => {
                            let completo = info.get_fullname().to_string();
                            match daemon.register(info) {
                                Ok(()) => registrado = Some(completo),
                                Err(erro) => println!("Anuncio mDNS falhou: {erro}"),
                            }
                        }
                        Err(erro) => println!("Anuncio mDNS falhou: {erro}"),
                    }
                }
                anunciados = atuais;
            }
            std::thread::sleep(CONFERIR);
        }
    });
    Ok(())
}

/// Procura servidores, como o celular fara. Devolve linhas "nome ip:porta".
pub fn procurar(prazo: Duration) -> io::Result<BTreeSet<String>> {
    let daemon = ligar()?;
    let eventos = daemon.browse(SERVICO).map_err(io::Error::other)?;
    let fim = Instant::now() + prazo;
    let mut achados = BTreeSet::new();
    while let Ok(evento) = eventos.recv_timeout(fim.saturating_duration_since(Instant::now())) {
        if let ServiceEvent::ServiceResolved(servico) = evento {
            let nome = servico
                .get_fullname()
                .strip_suffix(SERVICO)
                .map(|n| n.trim_end_matches('.'))
                .unwrap_or("?");
            for ip in servico.get_addresses_v4() {
                achados.insert(format!("{nome} em {ip}:{}", servico.get_port()));
            }
        }
    }
    let _ = daemon.shutdown();
    Ok(achados)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn anuncio_leva_nome_porta_e_ip() {
        let ip = Ipv4Addr::new(192, 168, 0, 2);
        let info = descrever("MEU PC!", &[ip], 47811).unwrap();
        assert_eq!(info.get_fullname(), "MEUPC._minhawebcam._tcp.local.");
        assert_eq!(info.get_port(), 47811);
        assert!(info.get_addresses_v4().contains(&ip));
        assert_eq!(info.get_property_val_str("v"), Some("1"));
    }

    #[test]
    fn nome_enorme_nao_quebra() {
        let info = descrever(&"a".repeat(500), &[Ipv4Addr::new(10, 0, 0, 2)], 1).unwrap();
        assert!(
            info.get_hostname()
                .split('.')
                .all(|parte| parte.len() <= 63)
        );
    }
}
