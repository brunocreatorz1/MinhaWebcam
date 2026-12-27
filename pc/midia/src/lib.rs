//! Canal de midia: pacotes de video (veja `protocol/README.md`, secao 5).
//!
//! `Emissor` divide um quadro em pacotes cifrados. `Receptor` faz o caminho
//! de volta e descarta o que for invalido, repetido ou atrasado.

mod emissor;
mod receptor;

pub use emissor::Emissor;
pub use receptor::{Quadro, Receptor};

/// Maior datagrama permitido pelo protocolo.
pub const DATAGRAMA_MAXIMO: usize = 1200;
pub const TAMANHO_CABECALHO: usize = 36;
const TAMANHO_ETIQUETA: usize = 16;
pub const DADOS_MAXIMOS: usize = DATAGRAMA_MAXIMO - TAMANHO_CABECALHO - TAMANHO_ETIQUETA;
pub const FRAGMENTOS_MAXIMOS: usize = 2048;

const VERSAO: u8 = 1;
const TIPO_VIDEO: u8 = 1;
const FLAG_KEYFRAME: u8 = 1;

/// Nonce: 4 bytes zero seguidos da sequencia.
fn nonce(sequencia: u64) -> aws_lc_rs::aead::Nonce {
    let mut bytes = [0u8; 12];
    bytes[4..].copy_from_slice(&sequencia.to_be_bytes());
    aws_lc_rs::aead::Nonce::assume_unique_for_key(bytes)
}

fn chave_aes(chave: &[u8; 32]) -> aws_lc_rs::aead::LessSafeKey {
    use aws_lc_rs::aead::{AES_256_GCM, LessSafeKey, UnboundKey};
    // So falha se o tamanho da chave estiver errado, e o tipo ja garante 32.
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, chave).expect("chave de 32 bytes"))
}

#[cfg(test)]
mod testes;
