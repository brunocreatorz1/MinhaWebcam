//! Cliente de teste: faz o papel do celular.

use std::io;
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use pareamento::{Lado, Troca, de_hex, para_hex};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use serde_json::json;

use crate::aparelhos::Credencial;
use crate::controle::{enviar, receber};
use crate::identidade::impressao_digital;

pub type Canal = StreamOwned<ClientConnection, TcpStream>;

/// Com impressao conhecida, so aceita aquele certificado. No primeiro
/// pareamento ainda nao ha impressao: quem protege e o PIN.
#[derive(Debug)]
struct SoEsteCertificado {
    impressao: Option<String>,
    provedor: Arc<CryptoProvider>,
}

impl ServerCertVerifier for SoEsteCertificado {
    fn verify_server_cert(
        &self,
        certificado: &CertificateDer<'_>,
        _intermediarios: &[CertificateDer<'_>],
        _nome: &ServerName<'_>,
        _ocsp: &[u8],
        _agora: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let conhecido = self
            .impressao
            .as_ref()
            .is_none_or(|esperada| *esperada == impressao_digital(certificado));
        if conhecido {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("certificado desconhecido".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        _mensagem: &[u8],
        _certificado: &CertificateDer<'_>,
        _assinatura: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 nao e aceito".into()))
    }

    // Confere que o servidor realmente possui a chave privada do certificado.
    fn verify_tls13_signature(
        &self,
        mensagem: &[u8],
        certificado: &CertificateDer<'_>,
        assinatura: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            mensagem,
            certificado,
            assinatura,
            &self.provedor.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provedor
            .signature_verification_algorithms
            .supported_schemes()
    }
}

pub fn conectar(endereco: SocketAddr, impressao: Option<&str>) -> io::Result<Canal> {
    let provedor = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let verificador = SoEsteCertificado {
        impressao: impressao.map(str::to_string),
        provedor: provedor.clone(),
    };
    let configuracao = ClientConfig::builder_with_provider(provedor)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verificador))
        .with_no_client_auth();

    let nome = ServerName::try_from("minhawebcam.local").map_err(io::Error::other)?;
    let conexao = ClientConnection::new(Arc::new(configuracao), nome).map_err(io::Error::other)?;
    let tcp = TcpStream::connect_timeout(&endereco, Duration::from_secs(3))?;
    tcp.set_read_timeout(Some(Duration::from_secs(5)))?;
    tcp.set_write_timeout(Some(Duration::from_secs(5)))?;
    Ok(StreamOwned::new(conexao, tcp))
}

/// Faz o pareamento como o celular fara. Exige que o `hello` ja tenha sido feito.
pub fn parear(canal: &mut Canal, pin: &str, nome: &str) -> io::Result<Credencial> {
    // A impressao digital do certificado que ESTA conexao recebeu.
    let impressao = canal
        .conn
        .peer_certificates()
        .and_then(|lista| lista.first())
        .map(|certificado| impressao_digital(certificado))
        .ok_or_else(|| io::Error::other("sem certificado do PC"))?;

    let (troca, minha) = Troca::iniciar(Lado::Celular, pin, &impressao);
    enviar(canal, &json!({"type": "pair", "pake": para_hex(&minha)}))?;

    let resposta = receber(canal)?;
    if resposta["code"] == "bloqueado" {
        return Err(io::Error::other(format!(
            "bloqueado, espere {} segundos",
            resposta["seconds"]
        )));
    }
    let chave = resposta["pake"]
        .as_str()
        .and_then(de_hex)
        .and_then(|dados| troca.terminar(&dados))
        .ok_or_else(|| io::Error::other("resposta invalida do PC"))?;

    let prova = para_hex(&chave.prova(Lado::Celular));
    enviar(
        canal,
        &json!({"type": "pair", "proof": prova, "name": nome}),
    )?;
    let resposta = receber(canal)?;
    if resposta["code"] == "pin" {
        return Err(io::Error::other("PIN errado"));
    }
    // O PC tambem precisa provar que sabe o PIN.
    let pc_confere = resposta["proof"]
        .as_str()
        .and_then(de_hex)
        .is_some_and(|prova| chave.confere(Lado::Pc, &prova));
    if !pc_confere {
        return Err(io::Error::other("o PC nao provou saber o PIN"));
    }
    match (
        resposta["device"].as_str(),
        resposta["token"].as_str().and_then(de_hex),
    ) {
        (Some(aparelho), Some(senha)) => Ok(Credencial {
            aparelho: aparelho.to_string(),
            senha,
        }),
        _ => Err(io::Error::other("o PC nao enviou a credencial")),
    }
}

/// Pareia usando o codigo lido no QR. A conexao precisa ter conferido a
/// impressao digital que veio no mesmo QR.
pub fn parear_qr(canal: &mut Canal, codigo: &[u8], nome: &str) -> io::Result<Credencial> {
    enviar(
        canal,
        &json!({"type": "pair", "qr": para_hex(codigo), "name": nome}),
    )?;
    let resposta = receber(canal)?;
    match (
        resposta["device"].as_str(),
        resposta["token"].as_str().and_then(de_hex),
    ) {
        (Some(aparelho), Some(senha)) => Ok(Credencial {
            aparelho: aparelho.to_string(),
            senha,
        }),
        _ => Err(io::Error::other("QR Code vencido ou ja usado")),
    }
}

/// Entra com a credencial salva, sem PIN. So envie em uma conexao que ja
/// conferiu a impressao digital do PC.
pub fn autenticar(canal: &mut Canal, credencial: &Credencial) -> io::Result<()> {
    enviar(
        canal,
        &json!({
            "type": "auth",
            "device": credencial.aparelho,
            "token": para_hex(&credencial.senha),
        }),
    )?;
    if receber(canal)?["type"] != "auth" {
        return Err(io::Error::other("aparelho nao reconhecido"));
    }
    Ok(())
}
