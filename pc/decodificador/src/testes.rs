use super::*;

/// 8 quadros de um padrao de teste, um keyframe a cada 4.
const AMOSTRA: &[u8] = include_bytes!("../testes-dados/amostra-640x360.h264");

/// Cada quadro da amostra comeca com um delimitador (NAL tipo 9).
fn quadros() -> Vec<&'static [u8]> {
    let inicios: Vec<usize> = (0..AMOSTRA.len().saturating_sub(5))
        .filter(|&i| AMOSTRA[i..i + 5] == [0, 0, 0, 1, 9])
        .collect();
    let fins = inicios.iter().skip(1).copied().chain([AMOSTRA.len()]);
    inicios
        .iter()
        .zip(fins)
        .map(|(&a, b)| &AMOSTRA[a..b])
        .collect()
}

#[test]
fn decodifica_h264_de_verdade() {
    let quadros = quadros();
    assert_eq!(quadros.len(), 8);
    let mut decodificador = Decodificador::novo().unwrap();
    let mut imagens = Vec::new();
    for (i, quadro) in quadros.iter().enumerate() {
        imagens.extend(
            decodificador
                .decodificar(quadro, i as u64 * 33_333)
                .unwrap(),
        );
    }
    assert!(!imagens.is_empty(), "nenhuma imagem saiu");
    for imagem in imagens {
        assert_eq!((imagem.largura, imagem.altura), (640, 360));
        assert!(imagem.dados.len() >= 640 * 360 * 3 / 2);
    }
}
