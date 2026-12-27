//! Pareamento por PIN (veja `protocol/README.md`, secao 4).
//!
//! 1. Cada lado envia uma mensagem calculada a partir do PIN (SPAKE2).
//! 2. Os dois chegam a mesma chave somente se o PIN for igual E se ambos
//!    estiverem vendo o mesmo certificado.
//! 3. Cada lado prova que tem a chave. O celular prova primeiro.

mod porteiro;

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};

pub use porteiro::{Porteiro, gerar_pin};

#[derive(Clone, Copy)]
pub enum Lado {
    Celular,
    Pc,
}

/// Troca em andamento. So pode ser terminada uma vez.
pub struct Troca {
    spake: Spake2<Ed25519Group>,
    impressao: String,
}

/// Chave obtida no fim da troca.
pub struct Chave {
    segredo: Vec<u8>,
    impressao: String,
}

impl Troca {
    /// `impressao` e a impressao digital do certificado que ESTE lado ve.
    pub fn iniciar(lado: Lado, pin: &str, impressao: &str) -> (Self, Vec<u8>) {
        let senha = Password::new(pin.as_bytes());
        let celular = Identity::new(format!("celular:{impressao}").as_bytes());
        let pc = Identity::new(format!("pc:{impressao}").as_bytes());
        let (spake, mensagem) = match lado {
            Lado::Celular => Spake2::<Ed25519Group>::start_a(&senha, &celular, &pc),
            Lado::Pc => Spake2::<Ed25519Group>::start_b(&senha, &celular, &pc),
        };
        let troca = Self {
            spake,
            impressao: impressao.to_string(),
        };
        (troca, mensagem)
    }

    /// `None` se a mensagem do outro lado for invalida.
    pub fn terminar(self, mensagem: &[u8]) -> Option<Chave> {
        let segredo = self.spake.finish(mensagem).ok()?;
        Some(Chave {
            segredo,
            impressao: self.impressao,
        })
    }
}

impl Chave {
    fn mac(&self, lado: Lado) -> Hmac<Sha256> {
        let rotulo: &[u8] = match lado {
            Lado::Celular => b"minhawebcam celular",
            Lado::Pc => b"minhawebcam pc",
        };
        let mut mac = <Hmac<Sha256>>::new_from_slice(&self.segredo)
            .expect("HMAC aceita chave de qualquer tamanho");
        mac.update(rotulo);
        mac.update(self.impressao.as_bytes());
        mac
    }

    /// Prova que este lado chegou a chave.
    pub fn prova(&self, lado: Lado) -> Vec<u8> {
        self.mac(lado).finalize().into_bytes().to_vec()
    }

    /// Confere a prova do outro lado em tempo constante (nao vaza pistas).
    pub fn confere(&self, lado: Lado, prova: &[u8]) -> bool {
        self.mac(lado).verify_slice(prova).is_ok()
    }
}

pub fn para_hex(dados: &[u8]) -> String {
    dados.iter().map(|b| format!("{b:02x}")).collect()
}

/// Aceita no maximo 64 bytes, o suficiente para as mensagens do pareamento.
pub fn de_hex(texto: &str) -> Option<Vec<u8>> {
    if texto.is_empty() || texto.len() > 128 || !texto.len().is_multiple_of(2) {
        return None;
    }
    if !texto.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..texto.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&texto[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn chaves(pin_celular: &str, ve_celular: &str, pin_pc: &str) -> (Chave, Chave) {
        let (celular, m1) = Troca::iniciar(Lado::Celular, pin_celular, ve_celular);
        let (pc, m2) = Troca::iniciar(Lado::Pc, pin_pc, "cert-do-pc");
        (celular.terminar(&m2).unwrap(), pc.terminar(&m1).unwrap())
    }

    #[test]
    fn mesmo_pin_confere_nos_dois_lados() {
        let (celular, pc) = chaves("123456", "cert-do-pc", "123456");
        assert!(pc.confere(Lado::Celular, &celular.prova(Lado::Celular)));
        assert!(celular.confere(Lado::Pc, &pc.prova(Lado::Pc)));
    }

    #[test]
    fn pin_errado_nao_confere() {
        let (celular, pc) = chaves("123457", "cert-do-pc", "123456");
        assert!(!pc.confere(Lado::Celular, &celular.prova(Lado::Celular)));
    }

    #[test]
    fn impostor_no_meio_nao_confere() {
        // PIN certo, mas o celular esta vendo o certificado de um intruso.
        let (celular, pc) = chaves("123456", "cert-do-intruso", "123456");
        assert!(!pc.confere(Lado::Celular, &celular.prova(Lado::Celular)));
    }

    #[test]
    fn prova_de_um_lado_nao_serve_para_o_outro() {
        let (celular, pc) = chaves("123456", "cert-do-pc", "123456");
        assert!(!celular.confere(Lado::Pc, &celular.prova(Lado::Celular)));
        assert!(!pc.confere(Lado::Celular, &[]));
    }

    #[test]
    fn hex_rejeita_lixo() {
        assert_eq!(de_hex(&para_hex(&[0, 15, 255])), Some(vec![0, 15, 255]));
        for ruim in ["", "0", "zz", "+1", "é0"] {
            assert!(de_hex(ruim).is_none(), "{ruim}");
        }
        assert!(de_hex(&"0".repeat(130)).is_none());
    }
}
