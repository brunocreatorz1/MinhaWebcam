//! Convite do QR Code: um codigo secreto, de uso unico e com validade,
//! que so quem esta olhando para a tela do PC consegue ler.

use std::net::Ipv4Addr;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use aws_lc_rs::{constant_time, rand};
use pareamento::{de_hex, para_hex};
use qrcode::render::unicode::Dense1x2;
use qrcode::{EcLevel, QrCode};

pub const VALIDADE: Duration = Duration::from_secs(5 * 60);
const INICIO: &str = "minhawebcam://pair?";

#[derive(Default)]
pub struct Convite {
    atual: Mutex<Option<(Vec<u8>, Instant)>>,
}

impl Convite {
    fn trancar(&self) -> MutexGuard<'_, Option<(Vec<u8>, Instant)>> {
        self.atual.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Cria um codigo novo. O anterior deixa de valer.
    pub fn gerar(&self, agora: Instant) -> Vec<u8> {
        let mut codigo = vec![0u8; 32];
        rand::fill(&mut codigo).expect("o sistema precisa fornecer numeros aleatorios");
        *self.trancar() = Some((codigo.clone(), agora + VALIDADE));
        codigo
    }

    /// Existe um codigo ainda dentro da validade?
    pub fn valido(&self, agora: Instant) -> bool {
        self.trancar()
            .as_ref()
            .is_some_and(|(_, fim)| agora < *fim)
    }

    /// `true` uma unica vez, para o codigo certo e dentro da validade.
    pub fn usar(&self, informado: &[u8], agora: Instant) -> bool {
        let mut atual = self.trancar();
        let valido = atual.as_ref().is_some_and(|(codigo, fim)| {
            agora < *fim && constant_time::verify_slices_are_equal(codigo, informado).is_ok()
        });
        if valido {
            *atual = None;
        }
        valido
    }
}

/// O que vai dentro do QR Code.
#[derive(Debug, PartialEq)]
pub struct Link {
    pub enderecos: Vec<Ipv4Addr>,
    pub porta: u16,
    pub impressao: String,
    pub codigo: Vec<u8>,
}

impl Link {
    pub fn texto(&self) -> String {
        let mut texto = format!(
            "{INICIO}v=1&port={}&fp={}&token={}",
            self.porta,
            self.impressao,
            para_hex(&self.codigo)
        );
        for ip in &self.enderecos {
            texto.push_str(&format!("&host={ip}"));
        }
        texto
    }

    pub fn ler(texto: &str) -> Option<Self> {
        let parametros = texto.trim().strip_prefix(INICIO)?;
        let (mut versao, mut porta, mut impressao, mut codigo) = (None, None, None, None);
        let mut enderecos = Vec::new();
        for parametro in parametros.split('&') {
            match parametro.split_once('=')? {
                ("v", valor) => versao = Some(valor),
                ("port", valor) => porta = valor.parse().ok(),
                ("fp", valor) => impressao = Some(valor.to_string()),
                ("token", valor) => codigo = de_hex(valor),
                ("host", valor) => enderecos.push(valor.parse().ok()?),
                _ => return None,
            }
        }
        if versao != Some("1") || enderecos.is_empty() {
            return None;
        }
        Some(Self {
            enderecos,
            porta: porta?,
            impressao: impressao?,
            codigo: codigo?,
        })
    }

    /// Desenha o QR Code com blocos, para aparecer no terminal escuro.
    pub fn desenho(&self) -> Option<String> {
        let qr = QrCode::with_error_correction_level(self.texto(), EcLevel::L).ok()?;
        Some(
            qr.render::<Dense1x2>()
                .dark_color(Dense1x2::Light)
                .light_color(Dense1x2::Dark)
                .build(),
        )
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn codigo_vale_uma_vez_e_expira() {
        let convite = Convite::default();
        let agora = Instant::now();
        assert!(!convite.usar(&[0; 32], agora));

        let codigo = convite.gerar(agora);
        assert!(!convite.usar(&[0; 32], agora));
        assert!(convite.usar(&codigo, agora));
        assert!(!convite.usar(&codigo, agora));

        let codigo = convite.gerar(agora);
        assert!(!convite.usar(&codigo, agora + VALIDADE));
    }

    #[test]
    fn codigo_novo_cancela_o_anterior() {
        let convite = Convite::default();
        let agora = Instant::now();
        let antigo = convite.gerar(agora);
        let novo = convite.gerar(agora);
        assert!(!convite.usar(&antigo, agora));
        assert!(convite.usar(&novo, agora));
    }

    #[test]
    fn link_vai_e_volta() {
        let link = Link {
            enderecos: vec![Ipv4Addr::new(192, 168, 0, 2), Ipv4Addr::new(10, 0, 0, 3)],
            porta: 47811,
            impressao: "ab".repeat(32),
            codigo: vec![7; 32],
        };
        assert_eq!(Link::ler(&link.texto()), Some(link));
        assert_eq!(Link::ler("https://exemplo"), None);
        assert_eq!(Link::ler("minhawebcam://pair?v=2"), None);
    }
}
