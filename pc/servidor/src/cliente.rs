//! Cliente de teste: faz o papel do celular.

use std::io;
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};

use crate::identidade::impressao_digital;

pub type Canal = StreamOwned<ClientConnection, TcpStream>;

/// So aceita o certificado cuja impressao digital ja conhecemos.
#[derive(Debug)]
struct SoEsteCertificado {
    impressao: String,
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
        if impressao_digital(certificado) == self.impressao {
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

pub fn conectar(endereco: SocketAddr, impressao: &str) -> io::Result<Canal> {
    let provedor = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let verificador = SoEsteCertificado {
        impressao: impressao.to_string(),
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
