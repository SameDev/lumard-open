# Desenvolvimento

O `apps/core-rs` não importa Vue, Tauri ou adaptadores de canal. Interfaces acessam o Core por HTTP e WebSocket local. O banco é inicializado pelo próprio Core Rust e a primeira migração é versionada em `packages/database/drizzle/0000_initial.sql`.

Para testar a conversa sem Ollama, use um servidor compatível com `POST /v1/chat/completions` ou injete um provider nos testes. A UI não simula respostas: quando o provider está indisponível, o Activity Stream informa a falha.
