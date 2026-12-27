# MinhaWebcam

Aplicativo open source que transforma um celular Android em webcam para
Windows 11, pela rede Wi-Fi local.

> **Status:** funcionando de ponta a ponta. O celular captura, codifica e
> envia o vídeo cifrado; o PC decodifica e mostra na câmera virtual
> "MinhaWebcam", pronta para OBS, Discord, Meet e similares. Ainda não há
> instalador para usuário final: por enquanto compila-se do código-fonte.

## Como funciona

```mermaid
flowchart LR
    subgraph Android
        CAM[Camera2] --> ENC[MediaCodec H.264]
    end
    subgraph Windows
        SRV[Servidor] --> DEC[Decodificador H.264<br/>Media Foundation]
        DEC -- "Named Pipe" --> VCAM[Câmera virtual<br/>DLL COM]
        VCAM --> APPS[OBS, Discord, Meet]
    end
    ENC -- "vídeo UDP cifrado<br/>AES-256-GCM" --> SRV
    ENC <-- "controle TLS 1.3" --> SRV
```

- **Descoberta:** o PC se anuncia na rede local por broadcast UDP e mDNS.
- **Pareamento:** QR Code de uso único com validade de 5 minutos, ou PIN
  de 6 dígitos com troca SPAKE2. Ao parear, o QR expira na hora; quando o
  aparelho desconecta, um QR novo aparece sozinho no servidor. Enter
  também gera um novo a qualquer momento.
- **Reconexão:** aparelho pareado volta sem PIN, com credencial guardada
  no Android Keystore e só o hash guardado no PC.
- **Vídeo:** 1280×720 a 30 fps, 6 Mbps, H.264 por hardware no celular,
  pacotes UDP cifrados com AES-256-GCM, remontagem com detecção de perda
  e anti-replay. Depois de uma perda, espera o próximo keyframe.
- **Câmera virtual:** um executável só. O servidor cria a câmera
  "MinhaWebcam" e entrega os quadros decodificados para a DLL que o
  Windows carrega no serviço de câmeras, por um Named Pipe com permissão
  restrita. Sem vídeo por mais de 2 segundos, a câmera mostra barras
  coloridas em vez de travar.

## Requisitos

- Windows 11 (build 22000 ou mais novo, para a câmera virtual de sessão)
- Celular Android 10 ou mais novo (API 29+)
- PC e celular na mesma rede Wi-Fi
- Para compilar: Rust 1.101+, Android Studio com JDK 25

## Compilando e rodando

PC (dentro da pasta `pc/`):

```powershell
cargo build --release
# Instala o componente da câmera (PowerShell como administrador):
.\instalar-camera.ps1
# Sobe o servidor; ele cria a câmera virtual e mostra o QR Code:
.\target\release\servidor.exe
```

Se o Windows pedir, libere o `servidor.exe` no firewall para redes
privadas. Depois abra o app no celular, escaneie o QR Code e escolha
**MinhaWebcam** no OBS, Discord ou app Câmera.

Android: abra a pasta `android/` no Android Studio e rode no aparelho.

Outros comandos do servidor: `--procurar`, `--testar`, `--parear PIN`,
`--qr LINK`, `--reconectar`, `--aparelhos`, `--revogar ID`.

## Estrutura do repositório

| Pasta | Conteúdo |
|---|---|
| `android/` | App Android (Kotlin, Jetpack Compose, Camera2, MediaCodec) |
| `pc/` | Servidor, decodificador e câmera virtual (Rust, Media Foundation) |
| `protocol/` | Especificação da comunicação entre celular e PC |

Dentro de `pc/`, cada crate tem um papel: `servidor` (rede, pareamento e
ponte de vídeo), `decodificador` (H.264 via Media Foundation), `midia`
(pacotes de vídeo cifrados), `pareamento` (PIN/SPAKE2), `vcam-source`
(DLL da câmera virtual), `vcam-id` (identificador do componente),
`camera-teste` e `vcam-check` (ferramentas de diagnóstico).

## Segurança

TLS 1.3 com conferência da impressão digital do certificado do PC,
pareamento por QR de uso único ou PIN com bloqueio após tentativas,
vídeo cifrado com AES-256-GCM e chave nova a cada transmissão. Detalhes
e limitações conhecidas em [SECURITY.md](SECURITY.md).

## Roteiro

- [x] Fase 0: preparação do ambiente
- [x] Fase 1: estrutura e especificação
- [x] Fase 2: câmera virtual no Windows
- [x] Fase 3: rede segura, descoberta e pareamento
- [x] Fase 4: app Android com envio de vídeo cifrado
- [x] Fase 5: integração — vídeo do celular na câmera virtual,
  executável único e QR Code com renovação automática
- [ ] Fase 6: testes longos, auditoria, instalador e publicação

Próximos passos conhecidos: pedido de keyframe ao perder pacote (hoje a
recuperação espera até 2 s), negociação real de resolução/fps, câmera
frontal e rotação no app, e CI compilando Windows e Android.

## Licença

[MIT](LICENSE)
