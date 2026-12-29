---
name: Lumard
description: Cor chapada, tipo grande e linhas finas. O laranja só aparece quando é a vez do usuário.
colors:
  light:
    bg: "#ffffff"
    surface: "#f3f3f2"
    rule: "#dcdad8"
    text: "#1a1a1a"
    text-dim: "#625d5a"
    band: "#1a1a1a"
  dark:
    bg: "#161616"
    surface: "#1f1f1e"
    rule: "#2e2d2c"
    text: "#f0efed"
    text-dim: "#a5a09c"
    band: "#0b0b0b"
  turn: "#db582a"
typography:
  ui: "Geist Variable"
  technical: "IBM Plex Mono"
  base: "15px"
rounded:
  control: "4px"
  surface: "6px"
---

# Design do Lumard

Os valores vivem em `src/theme.css`. A linguagem das páginas vive em `src/pages.css`. Este arquivo explica as decisões.

## A ideia

O Lumard é uma ferramenta de trabalho de uma pessoa só, aberta o dia inteiro. A tela responde primeiro a uma pergunta: tem alguma coisa esperando por mim? Por isso há uma cor só, e ela é reservada para essa resposta.

## Cor

- **Laranja `#db582a` significa "sua vez".** Decisão pendente, agente parado esperando resposta, pergunta do Lumard. Fora disso, só na marca e no rabo do Éle. Nunca em hover, foco, link, gráfico ou botão comum.
- Texto laranja usa `--turn-text`, que tem contraste nos dois temas. O laranja puro é fundo.
- Botão principal é tinta sobre fundo claro (ou o inverso no escuro).
- `--ok`, `--warn` e `--danger` são estados e sempre vêm com texto.
- `.band` pinta uma faixa escura nos dois temas: agentes, tela de voz e HUD.

### Estados de execução

| Estado | Linha do tempo | Listas |
| --- | --- | --- |
| Espera você | laranja | `--turn-text` |
| Executando | branco | texto normal |
| Concluído | cinza | `--ok` |
| Teste falhou | hachura vermelha | `--danger` |

A tela nunca diz que algo rodou quando só foi sugerido. A faixa de decisão mostra "Nada foi executado ainda", todos os argumentos da ferramenta e o prazo.

## Tipografia

Geist em tudo. IBM Plex Mono só para dado técnico: comando, caminho, hora, código. Tamanho mínimo de 13px. Frases com maiúscula só no início; sem caixa alta e sem letras espaçadas.

## Layout

- Menu de 216px; vira 58px abaixo de 1100px e barra inferior abaixo de 700px. Barra superior de 64px.
- Margem da página em `--page-x`: 40, 24 e 16px.
- Seção é um título com linha de 1px na cor do texto. Itens se separam com `--rule`. Sem cartões, sem gradiente. Sombra só no que flutua (modal, menu, HUD).
- O nome da página fica na barra superior e não se repete no conteúdo.

## Tema

Claro, escuro ou automático, salvo nas configurações do Core. `useTheme.ts` aplica `data-theme` no `<html>`.

## Marca

`BrandMark.vue`: um L e uma barra laranja. O L acompanha a cor do texto. Não girar, contornar ou usar como indicador de estado. Os ícones do aplicativo saem de `src-tauri/icons/icon.svg`.

## Éle

O mascote é um bichinho em pixel art, desenhado em `lib/eleSprite.ts` numa grade de 28x24. Corpo branco, contorno de tinta, rabo laranja.

- O estado aparece na pose, nunca só na cor: calmo, esperando, trabalhando, pensando, feliz, erro, dormindo, falando.
- Fica no rodapé do menu e em telas vazias. Quando há decisão em Hoje, sobe no botão Aprovar e some do menu.
- Fofo e simples. Não deve ficar esquisito nem competir com a informação.
- A pixel art do CLI é outra peça, proposital. Não alinhar uma à outra.

## Movimento

Hover em 120ms, seleção em 160ms, modal em 180ms. Só `transform` e `opacity`. A paleta de comandos abre sem animação. Com `prefers-reduced-motion`, o movimento some e o estado continua legível.

## Ícones

Lucide com traço de 1.5px, pela classe `icon-[lucide--nome]`. Botão só com ícone precisa de `aria-label`.

## Evitar nomes de classe do Tailwind

O CSS das páginas é próprio e o Tailwind gera utilitários para qualquer nome que encontrar. Classes como `collapse`, `container` e `fixed` colidem.
