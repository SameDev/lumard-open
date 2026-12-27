---
name: Lumard
description: Um diário de bordo de lançamento. O dia do usuário é o log de uma missão, carimbado com hora, e o Lumard só age com GO.
colors:
  ink: "#131313"
  surface-0: "#171717"
  surface-1: "#1c1c1c"
  surface-2: "#232323"
  surface-3: "#2a2a2a"
  stone: "#706a67"
  bone: "#f2eee9"
  text-dim: "#aaa39f"
  text-faint: "#97918d"
  ignition-orange: "#db582a"
  orange-soft: "#f08a5d"
  orange-dim: "#6e2f17"
  orange-ink: "#1a0d07"
  risk-ok: "#7db48a"
  risk-warn: "#d3a24e"
  risk-danger: "#d46a57"
typography:
  display-numeral:
    fontFamily: "Space Grotesk Variable, Space Grotesk, ui-sans-serif, sans-serif"
    fontSize: "92px"
    fontWeight: 300
    lineHeight: 0.85
    letterSpacing: "-0.04em"
    fontFeature: "tabular-nums"
  display-title:
    fontFamily: "Space Grotesk Variable, Space Grotesk, ui-sans-serif, sans-serif"
    fontSize: "44px"
    fontWeight: 500
    lineHeight: 1
    letterSpacing: "-0.035em"
  headline:
    fontFamily: "Space Grotesk Variable, Space Grotesk, ui-sans-serif, sans-serif"
    fontSize: "22px"
    fontWeight: 500
    letterSpacing: "-0.02em"
  title:
    fontFamily: "Space Grotesk Variable, Space Grotesk, ui-sans-serif, sans-serif"
    fontSize: "17px"
    fontWeight: 500
  body:
    fontFamily: "Fira Sans, ui-sans-serif, system-ui, sans-serif"
    fontSize: "15px"
    fontWeight: 400
    lineHeight: 1.45
  body-small:
    fontFamily: "Fira Sans, ui-sans-serif, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.45
  stamp:
    fontFamily: "Space Mono, ui-monospace, SFMono-Regular, Menlo, monospace"
    fontSize: "12px"
    fontWeight: 400
    fontFeature: "tabular-nums"
  stamp-small:
    fontFamily: "Space Mono, ui-monospace, SFMono-Regular, Menlo, monospace"
    fontSize: "11px"
    fontWeight: 700
rounded:
  xs: "4px"
  sm: "6px"
  md: "8px"
  round: "50%"
spacing:
  row: "13px"
  section: "52px"
  gutter: "56px"
  margin-pad: "28px"
components:
  go-button:
    backgroundColor: "{colors.ignition-orange}"
    textColor: "{colors.orange-ink}"
    typography: "{typography.stamp}"
    rounded: "{rounded.xs}"
    padding: "6px 12px"
  nogo-button:
    backgroundColor: "transparent"
    textColor: "{colors.text-dim}"
    typography: "{typography.stamp}"
    rounded: "{rounded.xs}"
    padding: "6px 12px"
  nav-item:
    textColor: "{colors.text-dim}"
    rounded: "{rounded.xs}"
    padding: "8px 10px"
  nav-item-active:
    backgroundColor: "{colors.surface-2}"
    textColor: "{colors.bone}"
  mission-item:
    textColor: "{colors.text-dim}"
    rounded: "{rounded.xs}"
    padding: "7px 10px"
  log-entry:
    textColor: "{colors.bone}"
    typography: "{typography.body}"
    padding: "13px 0"
  log-entry-now:
    textColor: "{colors.ignition-orange}"
    typography: "{typography.stamp}"
---

# Design System: Lumard

## Overview

**Creative North Star: "O Diário de Bordo de Lançamento"**

O dia do usuário é o log de uma missão. O Lumard registra cada coisa com hora e só age com GO. A interface é uma página de log datada em tinta noturna: o peso vem da escala (dia da semana em 44px), a separação vem de réguas cor de pedra, e o laranja de ignição aparece só onde algo está queimando agora. Em vez de cards, orbes e bolhas, há linhas, carimbos de hora e um ponto de ignição.

A densidade é de log: linhas de 13px de respiro vertical, texto de 15px, carimbos mono de 11–12px. Para uso longo, ao lado de um terminal, em sala escura. A tela inicial (Hoje) tem topo com data e numeral, régua fixa 08h–20h, log carimbado à esquerda e margem direita com a Ena, a lista GO/NO-GO e a faixa da música. A barra lateral traz o lockup "Lumard", a navegação e as Missões (projetos com código de 3 letras).

Recusa o painel escuro de cards com orbe brilhante que todo assistente usa. Chat em bolhas e status coloridos no canal vivo não fazem parte deste mundo.

**Key Characteristics:**
- Tinta neutra (#131313) com superfícies em quatro degraus tonais; sem sombras no cromo de Hoje.
- Linhas, não caixas: busca, composer, selects e botões de ícone são sublinhados ou réguas.
- Laranja de ignição como único sinal vivo; ok/aviso/perigo só para risco de ferramenta e erros.
- Tripla tipográfica com papéis fixos: Space Grotesk (numerais e títulos), Fira Sans (texto), Space Mono (carimbos e códigos).
- Importância codificada em diâmetro de ponto (5, 8, 14px na régua; 4, 7, 11px no log).
- Carimbo (L no quadro com o ponto do GO) como marca; a Ena como presença viva e estados de voz.

## Colors

Tinta neutra com pedra e osso, e um único fogo: o laranja de ignição.

### Primary
- **Laranja de ignição** (`ignition-orange`): reservado ao que está vivo: o ponto de ignição, a linha e a linha de log "agora", o botão GO e "registrar", o rótulo de GO pendente nas mensagens, o código da missão ativa, foco (outline 1.5px) e seleção de texto. Variantes: **Laranja suave** (`orange-soft`) para hover e texto sobre fundo quente; **Laranja apagado** (`orange-dim`) para o anel do ponto "agora", a borda da linha "agora" e o hover do check; **Tinta de laranja** (`orange-ink`) para texto sobre preenchimento laranja.

### Neutral
- **Tinta** (`ink`): chão do app, topbar e overlay de voz.
- **Superfícies 0 a 3** (`surface-0`..`surface-3`): barra lateral (0), hover e menus (1), item ativo e popovers (2), degrau reservado (3).
- **Pedra** (`stone`): base das réguas, em `rgba(112,106,103)` com alfa .16 (separador de linha), .26 (borda padrão) e .5 (borda forte); também sublinhados de links e riscos de itens concluídos.
- **Osso** (`bone`): texto principal.
- **Osso apagado** (`text-dim`) e **Osso distante** (`text-faint`): texto secundário e carimbos/rótulos.

### Risco (fora do canal vivo)
- **ok / aviso / perigo** (`risk-ok`, `risk-warn`, `risk-danger`): só para nível de risco de ferramenta, erros e telas herdadas. Nunca em log, régua, GO ou voz.

### Named Rules
**The Only Fire Rule.** O laranja marca o que está queimando agora: ignição, "agora", GO e GO pendente. Se um elemento não está vivo, ele é osso, pedra ou tinta.
**The No Status Color Rule.** O canal vivo (Hoje, voz, log do chat) não usa verde, azul ou amarelo para estado. Estado é ponto cheio, vazado, tamanho ou texto.

## Typography

**Display Font:** Space Grotesk Variable (fallback ui-sans-serif)
**Body Font:** Fira Sans 400/500/600 (fallback system-ui)
**Label/Mono Font:** Space Mono 400/700 (fallback ui-monospace)

**Character:** Grotesca geométrica para números e títulos curtos, humanista legível para o texto, mono de máquina de carimbar para hora e código. Fontes self-hosted via @fontsource, sem rede.

### Hierarchy
- **Display numeral** (300, 92px, 0.85, -0.04em, tabulares): horas trabalhadas ("0h00"); 76px abaixo de 1180px.
- **Display title** (500, 44px, 1, -0.035em): dia da semana em Hoje.
- **Headline** (500, 22px): títulos de seção ("Próximas ações"); estado de voz da margem em 20px; rótulo do modo voz em 30px.
- **Title** (500, 17px): faixa tocando; títulos de página de seção em 21px.
- **Body** (400, 15px, 1.45): texto de log, tarefas, mensagens do chat (1.65).
- **Body small** (400, 13px): detalhes, legendas, controles.
- **Stamp** (400, 11–12px, tabulares; 700 nos códigos de missão, "agora", GO/NO-GO): hora, tipo de entrada, rótulos de navegação (tracking .18em), códigos de 3 letras.

### Named Rules
**The Three Voices Rule.** Número ou título é Space Grotesk; frase é Fira Sans; hora, código e carimbo é Space Mono. Nada cruza.
**The Scale Is The Hierarchy Rule.** Hierarquia por tamanho e peso 300–500, não por caixa, cor ou negrito.

## Layout

Página de log centrada (máx. 1240px) com cabeçalho em linha (data à esquerda, numeral à direita), régua fixa e corpo em duas colunas: log fluido e margem de 300px (260px abaixo de 1180px), gap de 56px (36px no estreito), margem fixa sticky com filete de pedra à esquerda e 28px de respiro. Ritmo vertical de 13px nas linhas de log, 52px entre seções, 34px entre blocos da margem. A linha de log é uma grade de quatro colunas: hora 58px, ponto 20px, tipo 74px, texto fluido.

A régua é fixa de 08h às 20h (12 horas), com ticks a cada hora e rótulo a cada duas, trechos trabalhados em barra de 7px, pontos de entrada e a linha "agora" de 2px em laranja. Barra lateral de 252px (60px recolhida), topbar de 58px, largura mínima de corpo 960px. Chat: coluna de até 980px, mensagens como entradas de log em grade (carimbo 84px, texto fluido) com filete entre elas.

## Elevation & Depth

Plana por camadas tonais. Em Hoje e no chat não há sombra: profundidade vem dos degraus de superfície (0 a 3) e de filetes de pedra. O foco é um outline de 1.5px laranja com offset 2px. O ponto "agora" ganha um anel de 3px em laranja apagado (não é sombra de elevação).

### Shadow Vocabulary
- **Popover/modal** (`box-shadow: 0 24px 70px rgba(0,0,0,.5)`; menus `0 14px 32px rgba(0,0,0,.5)`): somente sobre diálogos, paleta de comandos e menus flutuantes herdados.

### Named Rules
**The Flat Log Rule.** Páginas de conteúdo não têm sombra. Só o que flutua sobre o conteúdo projeta sombra.

## Shapes

Geometria de instrumento: cantos pequenos (4px em botões, itens e carimbos; 6–8px em menus e modais), círculos exatos (50%) para pontos, checks, botões de mídia, avatar e launcher. Sem pílulas, sem cards: o limite de um elemento é um filete de pedra de 1px. A silhueta recorrente é o quadro de canto pequeno com um ponto: o carimbo da marca.

## Components

### Buttons
- **GO:** preenchimento laranja, texto tinta de laranja, Space Mono 12px 700, raio 4px, 6px 12px; hover opacidade .88; active escala .97. Também "registrar" e o play da faixa.
- **NO-GO:** transparente, borda de pedra forte, texto osso apagado; hover borda e texto mais claros.
- **Link (log-link):** texto osso com sublinhado de pedra 3px de offset.
- **Botão de ícone/mídia:** círculo de 36px, borda de pedra forte, sem preenchimento. Ícones são FontAwesome (herdado).

### Log entries
Grade hora · ponto · tipo · texto. Tipos: aviso, fala, decisão. Ponto: tamanho por importância; futuras ficam em osso apagado. Códigos de missão (mono 11px 700) antes do texto das falas; resultado de decisão GO em osso, NO-GO riscado em osso distante. A entrada "agora" é laranja, mono, com ponto de 10px e anel, inserida na posição cronológica.

### Inputs / Fields
- **Style:** sublinhado de 1px em pedra forte, fundo transparente, sem raio; seletores com seta desenhada em gradiente; caret laranja.
- **Focus:** outline laranja de 1.5px.
- **Captura rápida:** alternância mono "tarefa / ideia" (ativa em surface-2), campo, seletor de missão, "registrar".

### Navigation
Itens de 14px em osso apagado, hover em surface-1, ativo em surface-2 com osso pleno; rótulos de grupo em mono com tracking .18em. **Missões:** código mono de 3 letras (38px de coluna) + nome; código ativo em laranja. O código vem do nome (primeira, segunda e última consoante: Lumard vira LMD). Lockup: marca de 28px, "LUMARD" em Space Mono 700 15px com tracking .14em (caixa alta por CSS). No mini chat: marca de 26px e "LUMARD" em Space Mono 700 12px.

### Marca: Carimbo
O símbolo do Lumard é um carimbo de log: um L dentro de um quadro de canto 6/100 e o ponto do GO no canto superior direito. Tudo que o Lumard registra leva carimbo; a marca é o próprio carimbo. SVG 100x100, quadro com traço 8, L com traço 11 e ponta reta, ponto de raio 8 em (70,32).

- **Arquivos:** `src/assets/lumard-mark.svg` (osso + ponto laranja, sem fundo, para a interface sobre tinta), `public/favicon.svg` e `src-tauri/icons/icon.svg` (quadro preenchido de tinta para sobreviver em fundo claro). PNGs do Tauri: `32x32.png` (desenho reforçado), `128x128.png`, `icon.png` (512).
- **Reduções:** abaixo de 32px os traços engrossam (quadro 12, L 16, ponto 10), como no `favicon.svg`. Mínimo: 16px.
- **Cor:** quadro e L em osso sobre tinta ou em tinta sobre osso; o ponto é laranja quando há cor e acompanha o traço na versão de 1 cor. O ponto é o único fogo da marca.
- **Não fazer:** girar o quadro, arredondar o L, trocar o ponto de lugar, pôr o ponto em outra cor que não laranja, brilho ou sombra na marca, usar a marca como enfeite de estado (estado é da Ena).
- **ASCII (CLI):** `[L·]`.

### Hierarquia de símbolos
- **Carimbo** = o Lumard (sidebar, mini chat, ícone, favicon, boas-vindas do chat).
- **Ena** = o mascote, a presença viva: humores, voz e estados (launcher, margem de Hoje, Voice Stage, confirmações).
- **Prisma** = sub-marca da tutoria de matemática (glifo triangular no papel das mensagens).
- **Mascote do CLI** (também baseado na ENA de Joel G; `apps/cli/assets/mascot-reference.png`, pixel art no cabeçalho do terminal) = intencional; não alinhar à Ena.
Nenhum outro símbolo representa o Lumard.

### Chat
Mensagens sem bolha: coluna de carimbo (hora e papel) e texto, separadas por filete. Mensagens do assistente que anunciaram confirmação têm carimbo GO abaixo, mono 12px: pendente em laranja, confirmado em osso, rejeitado/expirado em osso distante. Composer é régua superior e inferior, sem caixa.

### Launcher
Botão circular de 50px, borda de osso apagado 1.5px sobre tinta, com a Ena de 32px (sem reações, só o estado do ouvido); com legenda, um balão de borda laranja apagada ao lado.

## Voice Stage (exceção documentada)

A tela de voz (`VoiceStage.vue`, a única: serve "tela cheia" de Hoje e o modo voz) é a única superfície com rosto e com cor fora da paleta tinta/osso/pedra/laranja. A máscara (`EnaMask.vue`) é um rosto cubista de meia-face azul e meia-face amarela, olhos triangulares, cabelo reto, inspirado na ENA de Joel G (interpretação própria em polígonos, sem arte copiada), com formas Bauhaus (círculo, quadrado, triângulo) ao redor.

- **Cor só na máscara.** Azul e amarelo vivem em variáveis do escopo `.ena`, nunca em `:root`, e nunca codificam estado. Estado é pose: olhos (semicerrados em idle, abertos ao ouvir, fechados e dessaturados em mudo, 35% em offline), boca (abre pelo nível real de áudio ao falar), círculo (cresce com o nível do microfone), triângulo (gira em passos de 120° ao pensar), ponto (laranja só quando vivo).
- **Blueprint + HUD:** grade fina, cantos de mira e leituras mono (estado, canal, nível, ouvido), todas de dado real. O nível é um espectro ASCII (`#` e `_`), nunca decoração.
- **Sinal real:** `voice.level` chega do ouvido enquanto escuta e, agora, enquanto fala (envelope do WAV tocado, ~130 ms). Sem nível, a boca fica quase fechada; nada anima sem dado.
- Movimento reduzido desliga animações e transições e deixa só a pose.

## Ena em todo o app

Ena é o mascote do Lumard: uma máscara desenhada no Penpot, sempre o mesmo vetor animado por pose (nada de GIF/raster).

- **Onde:** launcher flutuante, cabeçalho do chat (no lugar do cubo), estados vazios e de carregamento, diálogo e dock de confirmações, Hoje e tela de voz.
- **Humores:** os de voz (idle, listening, thinking, responding, speaking, muted, offline) mais working, happy, alert, error, curious, sleeping. Poses em `lib/voiceStage.ts`, reações a eventos do core em `lib/ena.ts`, estado compartilhado em `composables/useEna.ts`.
- **Cor por estado (revoga a regra anterior fora da tela de voz):** faíscas e onda usam `--tint` do humor: accent (vivo), ok (happy), warn (alert), danger (error), stone (inativo). Azul/amarelo da máscara continuam fixos.
- **Olhar:** os olhos seguem o ponteiro (`look`, desligável). Dorme após 3 min ocioso. Balão curto (`EnaCompanion`) só em eventos que merecem aviso (falha, GO pendente, commit, agente terminou).
- O launcher roda em webview própria sem o stream de eventos: só mostra o estado do ouvido, sem reações nem balão.
- Movimento reduzido desliga animações e deixa só a pose.

## Motion vocabulary (fora da tela de voz)

Cada linguagem só entra onde há dado real que a peça:

- **ASCII:** espectro do microfone na Voice Stage, spinner `| / - \` em "pensando" (chat e widget) e a linha nova de Atividade "digitada". Pausa com a janela oculta e com movimento reduzido (`useVisibleTicker`).
- **Blueprint + HUD:** grade e leituras da Voice Stage; gauges de Infra com cotas 0/25/50/75/100 e marca do limiar de 90; séries de Infra com grade e cotas de teto e zero.
- **Isométrico ("linha de pensamento"):** `AgentRunIso` no Terminal, tarefa > agente > relatório, a partir de `/v1/agent-runs`. Cubo laranja = rodando ou iniciando; vazado tracejado = esperando, interrompido, desconhecido ou ainda sem relatório; sólido em osso = concluído ou falhou (só com exit code observado). Nunca verde/vermelho, nunca "concluído" por palavra do agente.
- **Bauhaus:** círculo, quadrado e triângulo na máscara; o launcher troca círculo por quadrado arredondado ao pensar e falar.
- **Fora do escopo por falta de dado:** wireframe 3D e halftone. Log do dia, tarefas e memória não animam: legibilidade primeiro.

## Do's and Don'ts

### Do:
- **Do** usar laranja de ignição só para o que está vivo: ignição, "agora", GO, GO pendente, foco.
- **Do** carimbar tudo que o Lumard registra com hora em Space Mono, tabulares.
- **Do** separar com filetes de pedra (`rgba(112,106,103,.16)` entre linhas, `.26` e `.5` em bordas) em vez de caixas.
- **Do** codificar importância por diâmetro de ponto e hierarquia por escala.
- **Do** mostrar risco de ferramenta com texto e ok/aviso/perigo apenas nos lugares de risco.
- **Do** honrar prefers-reduced-motion nas animações da ignição.

### Don't:
- **Don't** usar cards, bolhas de chat, orbes brilhantes ou gradientes de brilho como presença do assistente. Única exceção: a máscara da Voice Stage.
- **Don't** colorir estado do canal vivo com verde, azul ou amarelo.
- **Don't** usar laranja como decoração, hover genérico ou fundo de superfícies.
- **Don't** misturar as três vozes tipográficas (hora em Fira, título em Mono).
- **Don't** sugerir que uma ação aconteceu antes do GO: pendente é laranja e rotulado, nunca resolvido visualmente.

## Not yet covered

Telas fora do conjunto prioritário (Tarefas, configurações, terminal) herdam tokens e fontes mas não foram redesenhadas; ainda carregam bordas de caixa, sombras leves (`0 10px 24px`), raios de 6–8px, ok/aviso/perigo em ícones e pílulas de modelo. A lista GO/NO-GO com itens e os controles de música não foram capturados populados. O launcher legendado/expandido e os estados animados da ignição foram verificados no código, não em movimento.
