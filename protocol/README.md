# Protocolo MinhaWebcam

Versão 1, **rascunho**. Pode mudar até a primeira versão pública.

Todos os números binários usam big-endian (byte mais significativo primeiro).

## 1. Visão geral

| Canal | Transporte | Porta padrão | Função |
|---|---|---|---|
| Descoberta | mDNS e broadcast UDP | 5353 e 47810 | Encontrar o PC |
| Controle | TCP com TLS 1.3 | 47811 | Pareamento e comandos |
| Mídia | UDP com AES-256-GCM | informada pelo PC | Vídeo (e áudio no futuro) |

O PC é o servidor. O celular inicia a conexão. O PC só aceita origens das faixas `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16` e `169.254.0.0/16`, além do próprio computador (`127.0.0.0/8`).

## 2. Descoberta

- mDNS: serviço `_minhawebcam._tcp.local.`, com o nome do computador, a porta, o IP local e o campo TXT `v=1`. O anúncio é atualizado quando o PC muda de rede
- Broadcast: o celular envia o texto `MINHAWEBCAM_DISCOVER 1` para a porta 47810. O PC responde com JSON de até 512 bytes:

```json
{"v": 1, "name": "nome-do-pc", "port": 47811}
```

A descoberta não é confiável por si só. A identidade do PC é verificada no pareamento.

## 3. Canal de controle

Cada mensagem é um tamanho de 4 bytes seguido de um JSON em UTF-8. O tamanho máximo é 65536 bytes. Mensagem maior, malformada ou fora de ordem encerra a conexão. A primeira mensagem é sempre `hello`. Antes da autenticação, só `hello`, `pair` e `ping` são aceitas, e a conexão sem autenticação dura no máximo 10 s.

Cada mensagem tem o campo `type` com o nome. Exemplos: `{"type": "hello", "v": 1}`, `{"type": "ping"}`, `{"type": "pong"}` e `{"type": "error", "code": "protocolo"}`.

| Mensagem | Sentido | Função |
|---|---|---|
| `hello` | ambos | Versão do protocolo |
| `pair` | ambos | Primeiro pareamento |
| `auth` | celular → PC | Reconexão de aparelho já pareado |
| `capabilities` | celular → PC | Câmeras, resoluções e codecs |
| `start_stream` | PC → celular | Codec, resolução, FPS, bitrate, porta UDP, sessão e chave |
| `stop_stream` | ambos | Parar o envio |
| `set_config` | ambos | Câmera, resolução, rotação e espelho |
| `request_keyframe` | PC → celular | Pedir um quadro completo |
| `stats` | PC → celular | Perdas e atraso, para ajustar o bitrate |
| `ping` / `pong` | ambos | Sinal de vida |
| `error` | ambos | Código e descrição do erro |

Depois de autenticado, o celular envia `capabilities` com o que sabe fazer: codecs, câmeras (frontal/traseira) com os tamanhos 16:9 que cada uma aceita para o codificador, e o fps máximo:

```json
{"type": "capabilities", "codecs": ["h264"], "max_fps": 30,
 "cameras": [{"facing": "front", "sizes": [[1920, 1080], [1280, 720]]},
             {"facing": "back", "sizes": [[1920, 1080], [1280, 720]]}]}
```

O PC escolhe a qualidade e responde `start_stream`, com os campos `codec`, `width`, `height`, `fps`, `bitrate`, `port` (UDP), `session` (inteiro de 32 bits) e `key` (32 bytes em hexadecimal). A escolha prefere um tamanho que todas as câmeras aceitam (para a troca de câmera não quebrar o codificador), nesta ordem: 1280×720, 1920×1080, 960×540, 854×480, 640×360. O fps é o menor entre 30 e o `max_fps` do celular, e o bitrate acompanha o tamanho (720p a 30 fps = 6 Mbps; 1080p = 10 Mbps; 480p = 2,5 Mbps). O celular pode mandar `prefer: [largura, altura]` com a qualidade que o usuário escolheu no app; o PC respeita se couber nas câmeras, senão usa o maior tamanho que couber sem passar do escolhido. Trocar a qualidade com a transmissão ativa faz o celular reconectar e renegociar. Sem lista de tamanhos, vale o padrão 1280×720 a 30 fps e 6 Mbps. Se o celular anunciar codecs sem `h264`, o PC responde o erro `codec` e encerra. O celular confere o `start_stream` (codec, tamanho par dentro dos limites) antes de aplicar no codificador; tamanhos diferentes de 1280×720 são reescalados no PC para o formato da câmera virtual.

`ping` é enviado a cada 0,5 s. Após 3 s sem resposta, a conexão é encerrada e o PC volta a aguardar. Se o vídeo perdeu pacotes, a resposta ao `ping` é `request_keyframe` em vez de `pong`.

## 4. Pareamento

### QR Code (recomendado)

```
minhawebcam://pair?v=1&port=<porta>&fp=<sha256-do-certificado>&token=<token>&host=<ip>
```

O celular só continua se o certificado do servidor tiver a impressão digital `fp`. O `token` é aleatório (32 bytes, em hexadecimal), de uso único e vale 5 minutos. `host` pode aparecer até 3 vezes, e o celular tenta cada endereço.

1. Celular: `{"type": "pair", "qr": "<token>", "name": "..."}`
2. PC: `{"type": "pair", "device": "...", "token": "..."}`, ou o erro `qr` e encerra

### PIN de 6 dígitos

O PIN nunca é enviado. Usa-se SPAKE2 (grupo Ed25519), uma troca do tipo PAKE: os dois lados provam que conhecem o PIN sem revelá-lo. A implementação está em `pc/pareamento`.

As identidades são `celular:<fp>` e `pc:<fp>`, onde `fp` é a impressão digital do certificado que cada lado vê. Os campos binários vão em hexadecimal.

1. Celular: `{"type": "pair", "pake": "..."}`
2. PC: `{"type": "pair", "pake": "..."}`
3. Celular: `{"type": "pair", "proof": "..."}`, com HMAC-SHA256(chave, `minhawebcam celular` + fp)
4. PC: `{"type": "pair", "proof": "...", "device": "...", "token": "..."}`, com o rótulo `minhawebcam pc`

A mensagem 3 pode levar `name`, o nome do aparelho mostrado no PC.

Erros: `pin` e `bloqueado` (com `seconds`). Cada conexão tem direito a uma tentativa, que conta a partir da mensagem 1.

Após 5 erros, o pareamento é bloqueado por 60 s e um novo PIN é gerado. O limite vale para o PC inteiro, não apenas por IP.

### Depois de parear

O PC entrega uma credencial aleatória própria daquele aparelho: `device` (16 bytes) e `token` (32 bytes). O celular a guarda protegida pelo Android Keystore, junto com a impressão digital do certificado. O PC guarda somente o SHA-256 do `token`.

Para reconectar, o celular confere a impressão digital do certificado e, depois do `hello`, envia `{"type": "auth", "device": "...", "token": "..."}`. O PC responde `{"type": "auth", "ok": true}`, ou o erro `auth` e encerra.

O usuário pode revogar aparelhos no PC. A revogação vale a partir da próxima conexão do aparelho.

## 5. Canal de mídia

Cada datagrama tem no máximo 1200 bytes: cabeçalho, dados cifrados e etiqueta de autenticação de 16 bytes.

| Posição | Bytes | Campo |
|---|---|---|
| 0 | 1 | versão (1) |
| 1 | 1 | tipo: 1 = vídeo, 2 = áudio |
| 2 | 1 | flags: bit 0 = keyframe |
| 3 | 1 | reservado (0) |
| 4 | 4 | sessão |
| 8 | 8 | sequência do pacote |
| 16 | 8 | timestamp em microssegundos |
| 24 | 4 | número do quadro |
| 28 | 2 | índice do fragmento |
| 30 | 2 | total de fragmentos (1 a 2048) |
| 32 | 2 | tamanho dos dados |
| 34 | 2 | reservado (0) |

- Chave: 32 bytes aleatórios, nova a cada `start_stream`.
- Nonce: 4 bytes zero seguidos da sequência. A sequência nunca se repete com a mesma chave.
- O cabeçalho é autenticado junto com os dados (AAD).
- Pacotes inválidos, repetidos ou de outra sessão são descartados em silêncio.

## 6. Quadros atrasados e perdidos

- O receptor não cria fila de quadros comprimidos antigos.
- Quadro incompleto é abandonado quando já passou do prazo.
- Como os quadros dependem dos anteriores, após uma perda o PC mantém a última imagem boa e envia `request_keyframe`.
- Cada keyframe leva junto a configuração do codec (SPS, PPS e VPS, quando houver).

## 7. Futuro

- Áudio em Opus, usando o tipo 2
- Modo USB: com USB Tethering o protocolo funciona sem mudanças. O ADB forward só transporta TCP e exigirá um modo próprio.
