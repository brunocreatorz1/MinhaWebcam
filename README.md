\# MinhaWebcam



Aplicativo open source que transforma um celular Android em webcam para Windows 11, via Wi-Fi e, opcionalmente, via cabo USB.



> \*\*Status:\*\* em desenvolvimento inicial. Ainda não há versão para instalar.



\## Objetivos



\- Baixo atraso, descartando quadros atrasados em vez de acumular fila

\- Recuperação automática quando a conexão cai

\- Conexão criptografada e pareamento por QR Code ou PIN

\- Sem marca d'água



\## Arquitetura planejada



```mermaid

flowchart LR

&#x20;   subgraph Android

&#x20;       CAM\[Camera2] --> GPU\[OpenGL ES]

&#x20;       GPU --> ENC\[MediaCodec]

&#x20;   end

&#x20;   subgraph Windows

&#x20;       DEC\[Decodificador por GPU] --> VCAM\[Câmera virtual]

&#x20;       VCAM --> APPS\[OBS, Discord, Meet]

&#x20;   end

&#x20;   ENC -- "vídeo" --> DEC

&#x20;   ENC <-- "controle (TLS 1.3)" --> DEC

```



\## Tecnologias



| Parte | Tecnologia |

|---|---|

| PC | Rust, Tauri 2, Media Foundation |

| Android | Kotlin, Jetpack Compose, Camera2, MediaCodec |



\## Estrutura do repositório



| Pasta | Conteúdo |

|---|---|

| `android/` | App Android |

| `pc/` | App para Windows e câmera virtual |

| `protocol/` | Especificação da comunicação |

| `assets/` | Ícones e imagens |



\## Requisitos previstos



\- Windows 11

\- Celular Android

\- Os dois na mesma rede Wi-Fi, ou um cabo USB



\## Roteiro



\- \[x] Fase 0: preparação do ambiente

\- \[ ] Fase 1: estrutura e especificação

\- \[ ] Fase 2: câmera virtual no Windows

\- \[ ] Fase 3: rede segura e descoberta automática

\- \[ ] Fase 4: app Android

\- \[ ] Fase 5: app desktop e integração

\- \[ ] Fase 6: testes, auditoria e publicação



\## Licença



\[MIT](LICENSE)

