//! Descobre o IP do PC na rede local, ignorando VPNs e placas virtuais.

use std::net::Ipv4Addr;

use netdev::interface::types::InterfaceType;

const MAXIMO: usize = 3;

/// So o que interessa de cada placa de rede.
struct Placa {
    ips: Vec<Ipv4Addr>,
    ligada: bool,
    tem_roteador: bool,
    fisica: bool,
    tunel: bool,
}

/// Fica com as placas ligadas a um roteador. As fisicas tem preferencia,
/// porque VPNs e maquinas virtuais criam placas falsas.
fn escolher(placas: &[Placa]) -> Vec<Ipv4Addr> {
    let candidatas = |so_fisicas: bool| -> Vec<Ipv4Addr> {
        placas
            .iter()
            .filter(|p| p.ligada && p.tem_roteador && !p.tunel && (p.fisica || !so_fisicas))
            .flat_map(|p| p.ips.iter().copied())
            .filter(Ipv4Addr::is_private)
            .take(MAXIMO)
            .collect()
    };
    let fisicas = candidatas(true);
    if fisicas.is_empty() {
        candidatas(false)
    } else {
        fisicas
    }
}

pub fn enderecos_locais() -> Vec<Ipv4Addr> {
    let placas: Vec<Placa> = netdev::get_interfaces()
        .iter()
        .map(|i| Placa {
            ips: i.ipv4.iter().map(|rede| rede.addr()).collect(),
            ligada: i.is_up() && !i.is_loopback(),
            tem_roteador: i.gateway.is_some(),
            fisica: i.is_physical(),
            tunel: matches!(
                i.if_type,
                InterfaceType::Tunnel | InterfaceType::Ppp | InterfaceType::ProprietaryVirtual
            ),
        })
        .collect();
    escolher(&placas)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn placa(ip: [u8; 4], tem_roteador: bool, fisica: bool, tunel: bool) -> Placa {
        Placa {
            ips: vec![ip.into()],
            ligada: true,
            tem_roteador,
            fisica,
            tunel,
        }
    }

    #[test]
    fn prefere_a_placa_de_verdade() {
        let placas = [
            placa([10, 8, 0, 2], true, false, true),     // VPN
            placa([172, 20, 0, 1], false, false, false), // maquina virtual
            placa([192, 168, 1, 4], true, true, false),  // Wi-Fi ou cabo
        ];
        assert_eq!(escolher(&placas), vec![Ipv4Addr::new(192, 168, 1, 4)]);
    }

    #[test]
    fn nunca_oferece_ip_publico() {
        assert!(escolher(&[placa([8, 8, 8, 8], true, true, false)]).is_empty());
    }
}
