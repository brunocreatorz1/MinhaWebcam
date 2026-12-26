# MinhaWebcam

Aplicativo open source que transforma um celular Android em webcam para Windows 11, via Wi-Fi e, opcionalmente, via cabo USB.

> **Status:** em desenvolvimento inicial. Ainda não há versão para instalar.

## Objetivos

- Baixo atraso, descartando quadros atrasados em vez de acumular fila
- Recuperação automática quando a conexão cai
- Conexão criptografada e pareamento por QR Code ou PIN
- Sem marca d'água

## Arquitetura planejada

```mermaid
flowchart LR
    subgraph Android
        CAM[Camera2] --> GPU[OpenGL ES]
        GPU --> ENC[MediaCodec]
    end
    subgraph Windows
        DEC[Decodificador por GPU] --> VCAM[Câmera virtual]
        VCAM --> APPS[OBS, Discord, Meet]
    end
    ENC -- "vídeo" --> DEC
    ENC <-- "controle (TLS 1.3)" --> DEC
```

## Tecnologias

| Parte | Tecnologia |
|---|---|
| PC | Rust, Tauri 2, Media Foundation |
| Android | Kotlin, Jetpack Compose, Camera2, MediaCodec |

## Estrutura do repositório

| Pasta | Conteúdo |
|---|---|
| `android/` | App Android |
| `pc/` | App para Windows e câmera virtual |
| `protocol/` | Especificação da comunicação |
| `assets/` | Ícones e imagens |

## Requisitos previstos

- Windows 11
- Celular Android
- Os dois na mesma rede Wi-Fi, ou um cabo USB

## Roteiro

- [x] Fase 0: preparação do ambiente
- [x] Fase 1: estrutura e especificação
- [ ] Fase 2: câmera virtual no Windows
- [ ] Fase 3: rede segura e descoberta automática
- [ ] Fase 4: app Android
- [ ] Fase 5: app desktop e integração
- [ ] Fase 6: testes, auditoria e publicação

## Licença

[MIT](LICENSE)
