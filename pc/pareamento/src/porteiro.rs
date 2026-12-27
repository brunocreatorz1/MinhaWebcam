//! Guarda o PIN atual e bloqueia quem fica chutando.

use std::time::{Duration, Instant};

pub const TENTATIVAS: u32 = 5;
pub const BLOQUEIO: Duration = Duration::from_secs(60);

/// PIN aleatorio de 6 digitos, todos com a mesma chance.
pub fn gerar_pin() -> String {
    // Descarta a sobra para nenhum numero ser mais provavel que outro.
    let limite = u32::MAX - u32::MAX % 1_000_000;
    loop {
        let mut bytes = [0u8; 4];
        getrandom::fill(&mut bytes).expect("o sistema precisa fornecer numeros aleatorios");
        let numero = u32::from_le_bytes(bytes);
        if numero < limite {
            return format!("{:06}", numero % 1_000_000);
        }
    }
}

pub struct Porteiro {
    pin: String,
    tentativas: u32,
    bloqueado_ate: Option<Instant>,
}

impl Porteiro {
    pub fn novo() -> Self {
        Self {
            pin: gerar_pin(),
            tentativas: 0,
            bloqueado_ate: None,
        }
    }

    pub fn pin(&self) -> &str {
        &self.pin
    }

    /// Pede para tentar. Devolve o PIN a usar, ou quanto falta do bloqueio.
    /// A tentativa ja conta aqui, mesmo que a conexao caia no meio.
    pub fn tentar(&mut self, agora: Instant) -> Result<String, Duration> {
        if let Some(fim) = self.bloqueado_ate {
            if agora < fim {
                return Err(fim - agora);
            }
            self.bloqueado_ate = None;
        }
        let pin = self.pin.clone();
        self.tentativas += 1;
        if self.tentativas >= TENTATIVAS {
            self.bloqueado_ate = Some(agora + BLOQUEIO);
            self.tentativas = 0;
            self.pin = gerar_pin();
        }
        Ok(pin)
    }

    /// Novo PIN a pedido do usuario. Nao desfaz um bloqueio em andamento.
    pub fn novo_pin(&mut self) {
        self.pin = gerar_pin();
    }

    /// Pareou: zera a contagem e troca o PIN, que so vale uma vez.
    pub fn sucesso(&mut self) {
        *self = Self::novo();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn pin_tem_seis_digitos() {
        for _ in 0..1000 {
            let pin = gerar_pin();
            assert_eq!(pin.len(), 6);
            assert!(pin.bytes().all(|b| b.is_ascii_digit()));
        }
    }

    #[test]
    fn bloqueia_depois_de_cinco_e_libera_depois() {
        let mut porteiro = Porteiro::novo();
        let agora = Instant::now();
        for _ in 0..TENTATIVAS {
            assert!(porteiro.tentar(agora).is_ok());
        }
        assert!(porteiro.tentar(agora).is_err());
        assert!(
            porteiro
                .tentar(agora + BLOQUEIO - Duration::from_secs(1))
                .is_err()
        );
        assert!(porteiro.tentar(agora + BLOQUEIO).is_ok());
    }

    #[test]
    fn pedir_pin_novo_nao_desbloqueia() {
        let mut porteiro = Porteiro::novo();
        let agora = Instant::now();
        for _ in 0..TENTATIVAS {
            porteiro.tentar(agora).unwrap();
        }
        porteiro.novo_pin();
        assert!(porteiro.tentar(agora).is_err());
    }

    #[test]
    fn acertar_na_quinta_nao_deixa_bloqueado() {
        let mut porteiro = Porteiro::novo();
        let agora = Instant::now();
        for _ in 0..TENTATIVAS {
            porteiro.tentar(agora).unwrap();
        }
        porteiro.sucesso();
        assert!(porteiro.tentar(agora).is_ok());
    }
}
