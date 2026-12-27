# Segurança inicial

- O Core escuta em loopback por padrão.
- `/health` é a única rota sem autenticação.
- O restante da API usa o token gerado em `auth.token`, com `0600`.
- Nenhuma ferramenta de shell existe neste recorte.
- O logger redige campos comuns de credencial e o header de autorização.
- O frontend não recebe credenciais de provider; elas ficam no processo do Core.
- `filesystem.read_file`/`filesystem.write_file` (atrás do toggle `Controle local`) só operam dentro dos diretórios listados em `FILESYSTEM_ALLOWED_PATHS` (padrão: `$HOME`); symlinks que apontem para fora da allowlist são rejeitados.
- Antes de alterar um arquivo, o Lumard guarda a versão anterior em `undo/` no diretório de dados (`0700`/`0600`), por até 7 dias, 100 alterações ou 200 MB. Essas cópias podem conter dados privados. Se a cópia falhar, nada é escrito.
