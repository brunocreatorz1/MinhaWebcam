use aws_lc_rs::aead::{Aad, LessSafeKey};

use crate::*;

/// Lado que envia. Um por `start_stream`, sempre com uma chave nova.
pub struct Emissor {
    chave: LessSafeKey,
    sessao: u32,
    sequencia: u64,
    quadro: u32,
}

impl Emissor {
    pub fn novo(chave: &[u8; 32], sessao: u32) -> Self {
        Self {
            chave: chave_aes(chave),
            sessao,
            sequencia: 0,
            quadro: 0,
        }
    }

    /// Divide um quadro em datagramas prontos para enviar.
    /// Devolve `None` se o quadro for vazio ou grande demais.
    pub fn pacotes(&mut self, dados: &[u8], keyframe: bool, tempo_us: u64) -> Option<Vec<Vec<u8>>> {
        let total = dados.len().div_ceil(DADOS_MAXIMOS);
        if total == 0 || total > FRAGMENTOS_MAXIMOS {
            return None;
        }
        let mut pacotes = Vec::with_capacity(total);
        for (indice, parte) in dados.chunks(DADOS_MAXIMOS).enumerate() {
            let mut cabecalho = [0u8; TAMANHO_CABECALHO];
            cabecalho[0] = VERSAO;
            cabecalho[1] = TIPO_VIDEO;
            cabecalho[2] = if keyframe { FLAG_KEYFRAME } else { 0 };
            cabecalho[4..8].copy_from_slice(&self.sessao.to_be_bytes());
            cabecalho[8..16].copy_from_slice(&self.sequencia.to_be_bytes());
            cabecalho[16..24].copy_from_slice(&tempo_us.to_be_bytes());
            cabecalho[24..28].copy_from_slice(&self.quadro.to_be_bytes());
            cabecalho[28..30].copy_from_slice(&(indice as u16).to_be_bytes());
            cabecalho[30..32].copy_from_slice(&(total as u16).to_be_bytes());
            cabecalho[32..34].copy_from_slice(&(parte.len() as u16).to_be_bytes());

            let mut cifrado = parte.to_vec();
            self.chave
                .seal_in_place_append_tag(
                    nonce(self.sequencia),
                    Aad::from(&cabecalho),
                    &mut cifrado,
                )
                .ok()?;
            // A sequencia nunca se repete com a mesma chave.
            self.sequencia += 1;

            let mut pacote = cabecalho.to_vec();
            pacote.append(&mut cifrado);
            pacotes.push(pacote);
        }
        self.quadro = self.quadro.wrapping_add(1);
        Some(pacotes)
    }
}
