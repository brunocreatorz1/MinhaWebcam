//! Decodificador H.264 usando o Media Foundation do Windows.
//!
//! Recebe um quadro por vez no formato Annex B (como o celular envia) e
//! devolve imagens em NV12. Por enquanto a decodificacao e feita na CPU.

/// Uma imagem decodificada.
pub struct Imagem {
    /// Tamanho visivel.
    pub largura: u32,
    pub altura: u32,
    /// NV12 como o decodificador entregou (pode ter bordas de alinhamento).
    pub dados: Vec<u8>,
}

#[cfg(windows)]
mod mf;
#[cfg(windows)]
pub use mf::Decodificador;

/// Fora do Windows nao ha decodificador; o resto do servidor continua valendo.
#[cfg(not(windows))]
pub struct Decodificador;

#[cfg(not(windows))]
impl Decodificador {
    pub fn novo() -> Result<Self, String> {
        Err("decodificador disponivel somente no Windows".into())
    }

    pub fn decodificar(&mut self, _dados: &[u8], _tempo_us: u64) -> Result<Vec<Imagem>, String> {
        Ok(Vec::new())
    }
}

#[cfg(all(test, windows))]
mod testes;
