use super::*;

const CHAVE: [u8; 32] = [7; 32];
const SESSAO: u32 = 42;

fn par() -> (Emissor, Receptor) {
    (
        Emissor::novo(&CHAVE, SESSAO),
        Receptor::novo(&CHAVE, SESSAO),
    )
}

fn entregar(receptor: &mut Receptor, pacotes: &[Vec<u8>]) -> Vec<Quadro> {
    pacotes.iter().filter_map(|p| receptor.receber(p)).collect()
}

#[test]
fn quadro_grande_chega_inteiro() {
    let (mut emissor, mut receptor) = par();
    let dados: Vec<u8> = (0..100_000u32).map(|i| i as u8).collect();
    let pacotes = emissor.pacotes(&dados, true, 123).unwrap();
    assert!(pacotes.iter().all(|p| p.len() <= DATAGRAMA_MAXIMO));
    let quadros = entregar(&mut receptor, &pacotes);
    assert_eq!(quadros.len(), 1);
    assert_eq!(quadros[0].dados, dados);
    assert!(quadros[0].keyframe);
    assert_eq!(quadros[0].tempo_us, 123);
}

#[test]
fn aceita_fora_de_ordem() {
    let (mut emissor, mut receptor) = par();
    let dados = vec![5u8; 5000];
    let mut pacotes = emissor.pacotes(&dados, false, 0).unwrap();
    pacotes.reverse();
    assert_eq!(entregar(&mut receptor, &pacotes)[0].dados, dados);
}

#[test]
fn ignora_repetido() {
    let (mut emissor, mut receptor) = par();
    let pacotes = emissor.pacotes(b"oi", false, 0).unwrap();
    assert_eq!(entregar(&mut receptor, &pacotes).len(), 1);
    assert_eq!(entregar(&mut receptor, &pacotes).len(), 0);
}

#[test]
fn qualquer_byte_alterado_descarta_o_pacote() {
    let (mut emissor, mut receptor) = par();
    let original = emissor.pacotes(b"imagem", false, 0).unwrap().remove(0);
    for posicao in 0..original.len() {
        let mut alterado = original.clone();
        alterado[posicao] ^= 1;
        assert!(receptor.receber(&alterado).is_none(), "byte {posicao}");
    }
    // O original continua valendo depois das tentativas falsas.
    assert!(receptor.receber(&original).is_some());
}

#[test]
fn ignora_outra_chave_e_outra_sessao() {
    let (_, mut receptor) = par();
    for mut intruso in [Emissor::novo(&[8; 32], SESSAO), Emissor::novo(&CHAVE, 1)] {
        let pacotes = intruso.pacotes(b"x", false, 0).unwrap();
        assert!(entregar(&mut receptor, &pacotes).is_empty());
    }
}

#[test]
fn quadro_atrasado_e_descartado() {
    let (mut emissor, mut receptor) = par();
    let velho = emissor.pacotes(&[1; 3000], false, 0).unwrap();
    let novo = emissor.pacotes(&[2; 3000], false, 1).unwrap();
    assert_eq!(entregar(&mut receptor, &novo)[0].numero, 1);
    assert!(entregar(&mut receptor, &velho).is_empty());
}

#[test]
fn nao_acumula_quadros_incompletos() {
    let (mut emissor, mut receptor) = par();
    let mut primeiros = Vec::new();
    for _ in 0..10 {
        let mut pacotes = emissor.pacotes(&[3; 3000], false, 0).unwrap();
        primeiros.push(pacotes.remove(0));
        assert!(entregar(&mut receptor, &primeiros[primeiros.len() - 1..]).is_empty());
    }
    let quadro = emissor.pacotes(b"ok", false, 0).unwrap();
    assert_eq!(entregar(&mut receptor, &quadro).len(), 1);
}

#[test]
fn recusa_quadro_vazio_ou_grande_demais() {
    let (mut emissor, _) = par();
    assert!(emissor.pacotes(&[], false, 0).is_none());
    let enorme = vec![0; DADOS_MAXIMOS * FRAGMENTOS_MAXIMOS + 1];
    assert!(emissor.pacotes(&enorme, false, 0).is_none());
}

#[test]
fn lixo_nao_derruba() {
    let (_, mut receptor) = par();
    for tamanho in [0, 1, 36, 52, 53, 1200, 5000] {
        assert!(receptor.receber(&vec![1; tamanho]).is_none());
    }
}

/// Mesmo resultado esperado pelo teste do app (`PacotesDeVideoTest.kt`).
/// Se um dos lados mudar o formato ou a cifra, um dos testes falha.
#[test]
fn igual_ao_app_android() {
    let (mut emissor, _) = par();
    let dados: Vec<u8> = (0..2500u32).map(|i| i as u8).collect();
    let mut tudo = emissor.pacotes(&dados, true, 123_456).unwrap();
    // O segundo quadro confere os contadores de quadro e de sequencia.
    tudo.extend(emissor.pacotes(b"oi", false, 156_789).unwrap());
    let resumo = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &tudo.concat());
    let hex: String = resumo.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(tudo.len(), 4);
    assert_eq!(
        hex,
        "7c455a8058a4d49d8b1d033455918bbde20a667520d863e57e6c4ff6add9b57d"
    );
}
