# Segurança

O projeto está em desenvolvimento inicial. As proteções abaixo são **metas** e ainda não foram implementadas nem auditadas.

## Proteções planejadas

- Criptografia da comunicação na rede local, com TLS 1.3 no canal de controle
- Proteção criptográfica também do canal de vídeo e áudio
- Pareamento por QR Code ou PIN de 6 dígitos
- Bloqueio temporário após tentativas erradas de PIN
- Conexões aceitas somente de endereços da rede local
- Validação de tamanho e formato de todo pacote recebido

## O que o projeto não protege

- Um computador ou celular já comprometido por programas maliciosos
- Pessoas com quem você compartilhou o QR Code ou o PIN

## Limitações conhecidas

- A biblioteca de pareamento (`spake2`, versão preliminar) não passou por auditoria independente
- A chave privada do PC fica na pasta de dados do usuário, ainda sem cifragem em disco

## Como relatar uma falha

Não abra uma issue pública. Use o botão **Report a vulnerability**, na aba **Security** do repositório no GitHub.

Informe como reproduzir o problema, a versão usada e o impacto esperado.
