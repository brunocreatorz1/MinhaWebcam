//! Imagem de teste em NV12: barras coloridas com uma faixa branca andando.
//!
//! NV12 guarda primeiro o brilho (Y) de cada ponto e depois a cor (U e V),
//! uma vez para cada bloco de 2x2 pontos.

pub const LARGURA: usize = 1280;
pub const ALTURA: usize = 720;

/// (Y, U, V) de cada barra: cinza, amarelo, ciano, verde, magenta, vermelho, azul.
const BARRAS: [(u8, u8, u8); 7] = [
    (180, 128, 128),
    (168, 44, 136),
    (145, 147, 44),
    (133, 63, 52),
    (63, 193, 204),
    (51, 109, 212),
    (28, 212, 120),
];

/// Desenha um quadro. `passo` e a distancia em bytes entre duas linhas.
///
/// `destino` precisa ter pelo menos `passo * ALTURA * 3 / 2` bytes.
pub fn desenhar(destino: &mut [u8], passo: usize, numero: u64) {
    let faixa = (numero as usize * 8) % LARGURA;
    let barra = |x: usize| BARRAS[x * BARRAS.len() / LARGURA];
    let (brilho, cor) = destino.split_at_mut(passo * ALTURA);

    for linha in brilho.chunks_mut(passo) {
        for (x, ponto) in linha[..LARGURA].iter_mut().enumerate() {
            let na_faixa = x >= faixa && x < faixa + 24;
            *ponto = if na_faixa { 235 } else { barra(x).0 };
        }
    }
    for linha in cor.chunks_mut(passo).take(ALTURA / 2) {
        for (i, par) in linha[..LARGURA].chunks_mut(2).enumerate() {
            let x = i * 2;
            let na_faixa = x >= faixa && x < faixa + 24;
            let (_, u, v) = if na_faixa { (0, 128, 128) } else { barra(x) };
            par[0] = u;
            par[1] = v;
        }
    }
}
